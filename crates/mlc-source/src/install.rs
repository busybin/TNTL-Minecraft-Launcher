use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mlc_model::{AssetIndex, Environment, Library, MavenName, VersionJson, allowed, classifier_for};
use mlc_store::RootLayout;

use crate::endpoints;
use crate::http::{DownloadOutcome, DownloadRequest, Http, SourceError};

#[derive(Debug, Clone)]
pub struct InstallEvent {
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Default)]
pub struct InstallReport {
    pub version_id: String,
    pub downloaded: usize,
    pub skipped: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub assets: bool,
    pub concurrency: usize,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            assets: true,
            concurrency: 8,
        }
    }
}

pub struct Installer<'a> {
    http: &'a Http,
    roots: RootLayout,
    env: Environment,
}

impl<'a> Installer<'a> {
    pub fn new(http: &'a Http, roots: RootLayout, env: Environment) -> Self {
        Self { http, roots, env }
    }

    /// Download everything needed to run `id`: version JSON, client jar,
    /// libraries, natives, asset index, assets and the logging config.
    pub fn install(
        &self,
        id: &str,
        options: &InstallOptions,
        progress: &mut dyn FnMut(InstallEvent),
    ) -> Result<InstallReport, SourceError> {
        let manifest = self.http.version_manifest()?;
        progress(InstallEvent {
            stage: "manifest",
            done: 1,
            total: 1,
        });

        // Version chain, target first.
        let mut chain = Vec::new();
        let mut current = Some(id.to_string());
        while let Some(version_id) = current {
            if chain.iter().any(|json: &VersionJson| json.id == version_id) {
                break;
            }
            let summary = self.http.find_version(&manifest, &version_id)?;
            let json = self.fetch_and_store_version(&summary)?;
            current = json.inherits_from.clone();
            chain.push(json);
        }
        progress(InstallEvent {
            stage: "metadata",
            done: chain.len(),
            total: chain.len(),
        });

        let mut queue: Vec<DownloadRequest> = Vec::new();
        let mut seen = HashSet::new();

        // Client jar of the first chain entry that has one.
        for version in &chain {
            if let Some(client) = version
                .downloads
                .as_ref()
                .and_then(|downloads| downloads.client.as_ref())
            {
                let dest = self.roots.client_jar(&version.id);
                if seen.insert(dest.clone()) {
                    let mut request = DownloadRequest::new(client.url.clone(), dest);
                    if let Some(sha1) = &client.sha1 {
                        request = request.with_sha1(sha1.clone());
                    }
                    if let Some(size) = client.size {
                        request = request.with_size(size);
                    }
                    queue.push(request);
                }
                break;
            }
        }

        let mut asset_index = None;
        for version in &chain {
            if asset_index.is_none() {
                asset_index.clone_from(&version.asset_index);
            }
            for library in &version.libraries {
                self.queue_library(library, &mut queue, &mut seen);
            }
            if let Some(logging) = version.logging.as_ref().and_then(|logging| logging.get("client"))
                && let Some(file) = &logging.file
                && let (Some(id), Some(url)) = (&file.id, &file.url)
            {
                let dest = self.roots.log_config(id);
                if seen.insert(dest.clone()) {
                    let mut request = DownloadRequest::new(url.clone(), dest);
                    if let Some(sha1) = &file.sha1 {
                        request = request.with_sha1(sha1.clone());
                    }
                    if let Some(size) = file.size {
                        request = request.with_size(size);
                    }
                    queue.push(request);
                }
            }
        }

        if let Some(index) = &asset_index {
            let dest = self.roots.asset_index(&index.id);
            if let Some(url) = &index.url
                && seen.insert(dest.clone())
            {
                let mut request = DownloadRequest::new(url.clone(), dest);
                if let Some(sha1) = &index.sha1 {
                    request = request.with_sha1(sha1.clone());
                }
                if let Some(size) = index.size {
                    request = request.with_size(size);
                }
                queue.push(request);
            }
        }

        let (downloaded, skipped, mut bytes) = self.download_all(&queue, options.concurrency)?;
        progress(InstallEvent {
            stage: "libraries",
            done: queue.len(),
            total: queue.len(),
        });

        if options.assets
            && let Some(index_ref) = &asset_index
        {
            let index_path = self.roots.asset_index(&index_ref.id);
            let bytes_json = std::fs::read(&index_path).map_err(|error| SourceError::Io {
                path: index_path.clone(),
                source: error,
            })?;
            let index: AssetIndex = serde_json::from_slice(&bytes_json).map_err(|error| SourceError::Io {
                path: index_path.clone(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
            })?;
            let mut assets = Vec::new();
            for object in index.objects.values() {
                let dest = self.roots.asset_object(&object.hash);
                if dest.exists() {
                    continue;
                }
                let prefix = object.hash.get(..2).unwrap_or("00");
                assets.push(
                    DownloadRequest::new(format!("{}{prefix}/{}", endpoints::RESOURCES, object.hash), dest)
                        .with_sha1(object.hash.clone())
                        .with_size(object.size),
                );
            }
            let total = assets.len();
            let (asset_downloaded, asset_skipped, asset_bytes) = self.download_all(&assets, options.concurrency)?;
            bytes += asset_bytes;
            progress(InstallEvent {
                stage: "assets",
                done: total,
                total,
            });
            return Ok(InstallReport {
                version_id: id.to_string(),
                downloaded: downloaded + asset_downloaded,
                skipped: skipped + asset_skipped,
                bytes,
            });
        }

        Ok(InstallReport {
            version_id: id.to_string(),
            downloaded,
            skipped,
            bytes,
        })
    }

    fn fetch_and_store_version(&self, summary: &mlc_model::VersionSummary) -> Result<VersionJson, SourceError> {
        let body = self.http.get_bytes(&summary.url, 16 * 1024 * 1024)?;
        if let Some(expected) = &summary.sha1 {
            let actual = mlc_store::sha1_bytes(&body);
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(SourceError::Hash {
                    path: self.roots.version_json(&summary.id),
                    expected: expected.clone(),
                    actual,
                });
            }
        }
        let json: VersionJson = serde_json::from_slice(&body).map_err(|error| SourceError::Io {
            path: self.roots.version_json(&summary.id),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
        })?;
        mlc_store::atomic_write(&self.roots.version_json(&summary.id), &body)?;
        Ok(json)
    }

    fn queue_library(
        &self,
        library: &Library,
        queue: &mut Vec<DownloadRequest>,
        seen: &mut HashSet<std::path::PathBuf>,
    ) {
        if !allowed(library.rules.as_deref().unwrap_or_default(), &self.env) {
            return;
        }
        let Some(name) = MavenName::parse(&library.name) else {
            return;
        };
        if let Some(artifact) = library
            .downloads
            .as_ref()
            .and_then(|downloads| downloads.artifact.as_ref())
        {
            let relative = artifact.path.clone().unwrap_or_else(|| name.path());
            let dest = self.roots.library(&relative);
            if seen.insert(dest.clone()) && !artifact.url.is_empty() {
                let mut request = DownloadRequest::new(artifact.url.clone(), dest);
                if let Some(sha1) = &artifact.sha1 {
                    request = request.with_sha1(sha1.clone());
                }
                if let Some(size) = artifact.size {
                    request = request.with_size(size);
                }
                queue.push(request);
            }
        }

        let os = self.env.os_name();
        let bits = self.env.arch.native_bits();
        if let Some(classifier) = classifier_for(os, bits, library) {
            let artifact = library
                .downloads
                .as_ref()
                .and_then(|downloads| downloads.classifiers.as_ref())
                .and_then(|classifiers| classifiers.get(&classifier));
            if let Some(artifact) = artifact {
                let relative = artifact
                    .path
                    .clone()
                    .unwrap_or_else(|| name.with_classifier(&classifier).path());
                let dest = self.roots.library(&relative);
                if seen.insert(dest.clone()) && !artifact.url.is_empty() {
                    let mut request = DownloadRequest::new(artifact.url.clone(), dest);
                    if let Some(sha1) = &artifact.sha1 {
                        request = request.with_sha1(sha1.clone());
                    }
                    if let Some(size) = artifact.size {
                        request = request.with_size(size);
                    }
                    queue.push(request);
                }
            }
        }
    }

    fn download_all(
        &self,
        requests: &[DownloadRequest],
        concurrency: usize,
    ) -> Result<(usize, usize, u64), SourceError> {
        if requests.is_empty() {
            return Ok((0, 0, 0));
        }
        let concurrency = concurrency.clamp(1, 32).min(requests.len());
        let next = AtomicUsize::new(0);
        let downloaded = AtomicUsize::new(0);
        let skipped = AtomicUsize::new(0);
        let bytes = AtomicUsize::new(0);
        let errors: Mutex<Vec<SourceError>> = Mutex::new(Vec::new());

        std::thread::scope(|scope| {
            for _ in 0..concurrency {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(request) = requests.get(index) else {
                            break;
                        };
                        let mut last = 0u64;
                        match self.http.download(request, &mut |size| {
                            bytes.fetch_add((size - last) as usize, Ordering::Relaxed);
                            last = size;
                        }) {
                            Ok(DownloadOutcome::AlreadyValid) => {
                                skipped.fetch_add(1, Ordering::Relaxed);
                            }
                            Ok(DownloadOutcome::Downloaded) => {
                                downloaded.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(error) => {
                                errors.lock().unwrap_or_else(|poison| poison.into_inner()).push(error);
                            }
                        }
                    }
                });
            }
        });

        if let Some(error) = errors
            .into_inner()
            .unwrap_or_else(|poison| poison.into_inner())
            .into_iter()
            .next()
        {
            return Err(error);
        }
        Ok((
            downloaded.load(Ordering::Relaxed),
            skipped.load(Ordering::Relaxed),
            bytes.load(Ordering::Relaxed) as u64,
        ))
    }
}
