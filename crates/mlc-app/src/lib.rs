//! Service layer shared by the command line and the desktop shell.
//!
//! Everything here is synchronous and UI agnostic: callers pass callbacks for
//! progress and log lines, and decide themselves whether to run on a worker
//! thread.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mlc_instance::Instance;
use mlc_java::JavaInstall;
use mlc_model::{Environment, MavenName, VersionJson};
use mlc_modpack::{Modpack, PackIndex};
pub use mlc_modpack::{PackEvent, PackReport};
use mlc_modrinth::{Filter, LocalMod, Modrinth, SearchHit};
pub use mlc_modrinth::{InstallEvent as ModInstallEvent, InstalledMod, ModUpdate, ProjectKind};
use mlc_resolve::{InstanceOptions, LaunchPlan, ResolveInput, VerifyMode, plan as build_plan};
pub use mlc_runtime::{InstalledRuntime, RuntimeEvent, RuntimeOffer};
use mlc_source::endpoints;
use mlc_source::{InstallEvent, InstallOptions, InstallReport, Installer, LoaderKind, LoaderVersion};
use mlc_store::RootLayout;
use serde::{Deserialize, Serialize};

pub use mlc_source::Http;

/// A launcher data directory: `instances/`, `versions/`, `libraries/`, `assets/`.
pub struct Launcher {
    pub root: PathBuf,
}

/// Copy of the pack index an instance was installed from.
pub const PACK_FILE: &str = "modpack.json";

/// Instance view for user interfaces.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceView {
    pub name: String,
    pub version_id: String,
    pub username: String,
    pub max_memory_mb: u32,
    pub java: Option<String>,
    pub imported: bool,
    pub dir: PathBuf,
    pub game_dir: PathBuf,
    pub installed: bool,
    pub last_log: Option<PathBuf>,
    /// Name of the Modrinth modpack the instance came from, if any.
    pub modpack: Option<String>,
}

/// Version entry for the install picker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionView {
    pub id: String,
    pub version_type: String,
    pub release_time: String,
    pub installed: bool,
}

/// Java runtime view for settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaView {
    pub path: PathBuf,
    pub major: u32,
    pub version: String,
    pub vendor: Option<String>,
}

/// Game version and mod loader an instance is built on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionEnvironment {
    pub game_version: String,
    /// `fabric`, `quilt`, `forge`, `neoforge`, or `None` for vanilla.
    pub loader: Option<String>,
}

/// One page of Modrinth search results, scoped to an instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModSearchPage {
    pub game_version: String,
    pub loader: String,
    pub hits: Vec<SearchHit>,
    pub total_hits: u32,
    pub offset: u32,
    pub limit: u32,
}

/// What the install command needs to know. A loader install writes the
/// loader's profile JSON first and then installs that version like any other,
/// so the vanilla parent comes down through `inheritsFrom`.
#[derive(Debug, Clone, Default)]
pub struct InstallRequest {
    /// Game version, e.g. `1.20.1`.
    pub version: String,
    pub loader: Option<LoaderKind>,
    /// Loader build; the newest stable one when omitted.
    pub loader_version: Option<String>,
    pub assets: bool,
    /// Register the result as an instance under this name.
    pub instance: Option<String>,
}

impl InstallRequest {
    pub fn new(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            assets: true,
            ..Self::default()
        }
    }

    pub fn with_loader(mut self, kind: LoaderKind, version: Option<String>) -> Self {
        self.loader = Some(kind);
        self.loader_version = version;
        self
    }

    /// Default instance name: `1.20.1` for vanilla, `1.20.1-fabric` otherwise.
    pub fn instance_name(&self) -> String {
        match self.loader {
            Some(kind) => sanitize_name(&format!("{}-{}", self.version, kind.key())),
            None => sanitize_name(&self.version),
        }
    }
}

/// Result of installing a Modrinth modpack.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModpackReport {
    /// Instance the pack was registered as.
    pub instance: String,
    /// Pack name as written in its index.
    pub name: String,
    pub game_version: String,
    /// `fabric`, `quilt`, `forge`, `neoforge`, or `None` for a vanilla pack.
    pub loader: Option<String>,
    pub version_id: String,
    pub files: PackReport,
}

/// What a `.mrpack` asks for, readable before anything is downloaded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModpackInfo {
    pub name: String,
    pub summary: String,
    pub game_version: String,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    /// Number of files the client needs.
    pub files: usize,
    pub bytes: u64,
}

/// Read a pack's index without installing it.
pub fn modpack_info(archive: &Path) -> Result<ModpackInfo> {
    let pack = Modpack::open(archive)?;
    let (loader, loader_version) = match pack.loader() {
        Some((loader, version)) => (Some(loader.key().to_string()), version),
        None => (None, None),
    };
    Ok(ModpackInfo {
        name: pack.name(),
        summary: pack.index.summary.clone(),
        game_version: pack.game_version()?,
        loader,
        loader_version,
        files: pack.client_files().count(),
        bytes: pack.client_files().map(|file| file.file_size).sum(),
    })
}

impl Launcher {
    pub fn from_root(root: Option<PathBuf>) -> Self {
        let root = root.unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("mc-launcher")
        });
        Self { root }
    }

    pub fn layout(&self) -> RootLayout {
        RootLayout::new(&self.root)
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn instance_dir(&self, name: &str) -> Result<PathBuf> {
        validate_name(name)?;
        Ok(self.instances_dir().join(name))
    }

    pub fn load_instance(&self, name: &str) -> Result<Instance> {
        let dir = self.instance_dir(name)?;
        Instance::load(&dir).with_context(|| format!("cannot load instance {name} at {}", dir.display()))
    }

    pub fn create_instance(&self, instance: &Instance) -> Result<PathBuf> {
        let dir = self.instance_dir(&instance.name)?;
        if dir.join(mlc_instance::INSTANCE_FILE).exists() {
            bail!("instance {} already exists; pick another name", instance.name);
        }
        instance.save(&dir)?;
        Ok(dir)
    }

    pub fn save_instance(&self, instance: &Instance) -> Result<PathBuf> {
        let dir = self.instance_dir(&instance.name)?;
        instance.save(&dir)?;
        Ok(dir)
    }

    /// Move an instance directory and update the name inside `instance.json`.
    pub fn rename_instance(&self, old: &str, new: &str) -> Result<PathBuf> {
        validate_name(new)?;
        let old_dir = self.instance_dir(old)?;
        let new_dir = self.instance_dir(new)?;
        if old == new {
            return Ok(old_dir);
        }
        if !old_dir.join(mlc_instance::INSTANCE_FILE).exists() {
            bail!("instance {old} does not exist");
        }
        if new_dir.exists() {
            bail!("instance {new} already exists; pick another name");
        }
        fs::rename(&old_dir, &new_dir).with_context(|| format!("cannot rename {old} to {new}"))?;
        let mut instance = Instance::load(&new_dir)?;
        instance.name = new.to_string();
        instance.save(&new_dir)?;
        Ok(new_dir)
    }

    /// Delete an instance directory (game files inside it included).
    pub fn delete_instance(&self, name: &str) -> Result<()> {
        let dir = self.instance_dir(name)?;
        if dir.exists() {
            fs::remove_dir_all(&dir).with_context(|| format!("cannot delete {}", dir.display()))?;
        }
        Ok(())
    }

    /// Register an existing `.minecraft` directory as an instance without
    /// copying anything: the instance keeps a pointer to that root.
    pub fn import_instance(&self, path: &Path, name: Option<&str>, version: Option<&str>) -> Result<Instance> {
        let versions_dir = path.join("versions");
        if !versions_dir.is_dir() {
            bail!("{} does not look like a .minecraft directory", path.display());
        }
        let mut found: Vec<(String, String)> = Vec::new();
        for entry in fs::read_dir(&versions_dir)?.flatten() {
            let json_path = entry
                .path()
                .join(format!("{}.json", entry.file_name().to_string_lossy()));
            let Ok(bytes) = fs::read(&json_path) else {
                continue;
            };
            let Ok(json) = serde_json::from_slice::<VersionJson>(&bytes) else {
                continue;
            };
            found.push((json.release_time.unwrap_or_default(), json.id));
        }
        if found.is_empty() {
            bail!("no versions found in {}", versions_dir.display());
        }
        let version_id = match version {
            Some(wanted) => {
                if !found.iter().any(|(_, id)| id.as_str() == wanted) {
                    bail!("version {wanted} not found in {}", versions_dir.display());
                }
                wanted.to_string()
            }
            None => {
                found.sort();
                found.last().map(|(_, id)| id.clone()).unwrap()
            }
        };
        let instance_name = name
            .map(ToString::to_string)
            .unwrap_or_else(|| sanitize_name(&version_id));
        validate_name(&instance_name)?;
        let dir = self.instance_dir(&instance_name)?;
        if dir.join(mlc_instance::INSTANCE_FILE).exists() {
            bail!("instance {instance_name} already exists; pick another name");
        }
        let mut instance = Instance::new(&instance_name, &version_id);
        instance.root = Some(path.to_path_buf());
        instance.game_dir = Some(path.to_path_buf());
        instance.save(&dir)?;
        Ok(instance)
    }

    /// Read `id` and its `inheritsFrom` chain from disk.
    pub fn load_chain(&self, layout: &RootLayout, id: &str) -> Result<Vec<VersionJson>> {
        let mut chain = Vec::new();
        let mut current = Some(id.to_string());
        while let Some(version_id) = current {
            if chain.iter().any(|json: &VersionJson| json.id == version_id) {
                break;
            }
            if chain.len() > 16 {
                bail!("version inheritance chain is too deep at {version_id}");
            }
            let path = layout.version_json(&version_id);
            let bytes = fs::read(&path).with_context(|| {
                format!(
                    "version {version_id} is not installed ({}); run `mlc install {version_id}`",
                    path.display()
                )
            })?;
            let json: VersionJson = serde_json::from_slice(&bytes)
                .with_context(|| format!("invalid version json at {}", path.display()))?;
            current = json.inherits_from.clone();
            chain.push(json);
        }
        Ok(chain)
    }

    pub fn required_java(&self, chain: &[VersionJson]) -> u32 {
        chain
            .iter()
            .find_map(|version| version.java_version.as_ref().and_then(|java| java.major_version))
            .unwrap_or(8)
    }

    pub fn resolve_java(&self, chain: &[VersionJson], override_path: Option<&Path>) -> (PathBuf, Option<JavaInstall>) {
        if let Some(path) = override_path {
            return (path.to_path_buf(), None);
        }
        let required = self.required_java(chain);
        let installs = self.java_installs();
        match mlc_java::select(&installs, required) {
            Some(install) => (install.path.clone(), Some(install.clone())),
            None => (PathBuf::from(if cfg!(windows) { "java.exe" } else { "java" }), None),
        }
    }

    /// Directory holding the runtimes this launcher downloaded itself.
    pub fn java_dir(&self) -> PathBuf {
        self.root.join("java")
    }

    /// Managed runtimes first, then whatever the machine already has.
    fn java_installs(&self) -> Vec<JavaInstall> {
        let mut installs = mlc_java::discover_in(&self.java_dir());
        installs.extend(mlc_java::discover());
        installs
    }

    pub fn plan_instance(&self, instance: &Instance, java: Option<&Path>, verify: VerifyMode) -> Result<LaunchPlan> {
        let instance_dir = self.instance_dir(&instance.name)?;
        let layout = instance.layout(&self.root);
        let chain = self.load_chain(&layout, &instance.version_id)?;
        let (java_path, _) = self.resolve_java(&chain, java.or(instance.java.as_deref()));
        let account = mlc_auth::Account::offline(&instance.username)?;
        let mut options = InstanceOptions::new(instance.game_dir(&instance_dir), instance.natives_dir(&instance_dir));
        options.java = java_path;
        options.min_memory_mb = instance.min_memory_mb;
        options.max_memory_mb = instance.max_memory_mb;
        options.extra_jvm_args = instance.jvm_args.clone();
        options.extra_game_args = instance.game_args.clone();
        options.width = instance.width;
        options.height = instance.height;
        let input = ResolveInput {
            chain,
            roots: layout,
            env: Environment::current(),
            account,
            options,
            verify,
            library_base_url: endpoints::LIBRARIES.to_string(),
            launcher_version: env!("CARGO_PKG_VERSION").to_string(),
        };
        Ok(build_plan(&input)?)
    }

    /// Instances with enough derived data to render a list.
    pub fn instance_views(&self) -> Result<Vec<InstanceView>> {
        let mut views = Vec::new();
        for instance in list_instances(self)? {
            let dir = self.instance_dir(&instance.name)?;
            let game_dir = instance.game_dir(&dir);
            let layout = instance.layout(&self.root);
            views.push(InstanceView {
                installed: layout.version_json(&instance.version_id).exists(),
                last_log: newest_log(&dir),
                name: instance.name,
                version_id: instance.version_id,
                username: instance.username,
                max_memory_mb: instance.max_memory_mb,
                java: instance.java.map(|path| path.display().to_string()),
                imported: instance.root.is_some(),
                dir: dir.clone(),
                game_dir,
                modpack: modpack_name(&dir),
            });
        }
        Ok(views)
    }

    /// Versions already present in `versions/`.
    pub fn installed_versions(&self) -> Vec<String> {
        let dir = self.root.join("versions");
        let mut versions = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let id = entry.file_name().to_string_lossy().to_string();
                if self.layout().version_json(&id).exists() {
                    versions.push(id);
                }
            }
        }
        versions.sort();
        versions
    }

    pub fn versions(&self, snapshots: bool) -> Result<Vec<VersionView>> {
        let http = Http::new()?;
        let manifest = http.version_manifest()?;
        let installed = self.installed_versions();
        Ok(manifest
            .versions
            .into_iter()
            .filter(|version| snapshots || version.version_type == "release")
            .map(|version| VersionView {
                installed: installed.contains(&version.id),
                id: version.id,
                version_type: version.version_type,
                release_time: version.release_time.unwrap_or_default(),
            })
            .collect())
    }

    /// Loader builds published for a game version, newest first.
    pub fn loader_versions(&self, game: &str, kind: LoaderKind) -> Result<Vec<LoaderVersion>> {
        let http = Http::new()?;
        if let Some(forge) = mlc_forge::ForgeKind::from_loader(kind) {
            return Ok(mlc_forge::versions(&http, forge, game)?);
        }
        Ok(http.loader_versions(kind, game)?)
    }

    /// Download a version (and its loader, if asked) and optionally register it
    /// as an instance.
    pub fn install(
        &self,
        request: &InstallRequest,
        progress: &(dyn Fn(InstallEvent) + Send + Sync),
    ) -> Result<InstallReport> {
        if let Some(name) = request.instance.as_deref() {
            validate_name(name)?;
            let dir = self.instance_dir(name)?;
            if dir.join(mlc_instance::INSTANCE_FILE).exists() {
                bail!("instance {name} already exists; pick another name");
            }
        }

        let http = Http::new()?;
        let target = match request.loader {
            Some(kind) if kind.is_installer() => self.install_forge(&http, request, kind, progress)?,
            Some(kind) => {
                let (id, profile) =
                    self.loader_profile(&http, &request.version, kind, request.loader_version.as_deref())?;
                mlc_store::atomic_write(&self.layout().version_json(&id), &profile)?;
                id
            }
            None => request.version.clone(),
        };

        let options = InstallOptions {
            assets: request.assets,
            ..InstallOptions::default()
        };
        let installer = Installer::new(&http, self.layout(), Environment::current());
        let report = installer.install(&target, &options, progress)?;
        if let Some(name) = request.instance.as_deref() {
            let instance = Instance::new(name, &target);
            self.create_instance(&instance)?;
        }
        Ok(report)
    }

    /// Install a Modrinth modpack: the game version, its loader, then the pack's
    /// files and overrides. The pack is registered as an instance.
    pub fn install_modpack(
        &self,
        archive: &Path,
        instance: Option<&str>,
        version_progress: &(dyn Fn(InstallEvent) + Send + Sync),
        pack_progress: &(dyn Fn(PackEvent) + Send + Sync),
    ) -> Result<ModpackReport> {
        let pack = Modpack::open(archive)?;
        let game = pack.game_version()?;
        let name = match instance {
            Some(name) => {
                validate_name(name)?;
                name.to_string()
            }
            None => sanitize_name(&pack.name()),
        };
        let mut request = InstallRequest::new(&game);
        request.instance = Some(name.clone());
        if let Some((loader, version)) = pack.loader() {
            let kind =
                LoaderKind::from_key(loader.key()).with_context(|| format!("unsupported pack loader {loader}"))?;
            request.loader = Some(kind);
            request.loader_version = version;
        }
        let report = self.install(&request, version_progress)?;

        let instance = self.load_instance(&name)?;
        let instance_dir = self.instance_dir(&name)?;
        let game_dir = instance.game_dir(&instance_dir);
        let http = Http::new()?;
        let files = pack.install(&http, &game_dir, &mut |event| pack_progress(event))?;
        mlc_store::atomic_write_json(&instance_dir.join(PACK_FILE), &pack.index)?;
        Ok(ModpackReport {
            instance: name,
            name: pack.name(),
            game_version: game,
            loader: request.loader.map(|kind| kind.key().to_string()),
            version_id: report.version_id,
            files,
        })
    }

    /// Forge and NeoForge run their own installer over the vanilla client jar,
    /// so that version has to be installed before the loader is.
    fn install_forge(
        &self,
        http: &Http,
        request: &InstallRequest,
        kind: LoaderKind,
        progress: &(dyn Fn(InstallEvent) + Send + Sync),
    ) -> Result<String> {
        let forge = mlc_forge::ForgeKind::from_loader(kind)
            .with_context(|| format!("{kind} does not install from an installer jar"))?;
        let options = InstallOptions {
            assets: request.assets,
            ..InstallOptions::default()
        };
        Installer::new(http, self.layout(), Environment::current()).install(&request.version, &options, progress)?;

        let java = self.java_for_version(&request.version)?;
        let installer = mlc_forge::ForgeInstaller::new(http, self.layout(), java);
        let version = match request.loader_version.clone() {
            Some(version) => version,
            None => {
                installer
                    .versions(forge, &request.version)?
                    .into_iter()
                    .next()
                    .with_context(|| format!("no {forge} build is published for {}", request.version))?
                    .version
            }
        };
        let installed = installer.install(forge, &request.version, &version, progress)?;
        Ok(installed.version_id)
    }

    /// Java runtime the game version asks for; the installer processors run on it.
    fn java_for_version(&self, version_id: &str) -> Result<PathBuf> {
        let path = self.layout().version_json(version_id);
        let bytes = fs::read(&path).with_context(|| format!("version {version_id} is not installed"))?;
        let json: VersionJson =
            serde_json::from_slice(&bytes).with_context(|| format!("invalid version json at {}", path.display()))?;
        let required = json
            .java_version
            .as_ref()
            .and_then(|java| java.major_version)
            .unwrap_or(8);
        match mlc_java::select(&self.java_installs(), required) {
            Some(install) => Ok(install.path.clone()),
            None => {
                bail!("no Java {required} runtime found; install one from the settings page or point JAVA_HOME at it")
            }
        }
    }

    /// Java runtimes Mojang publishes for this platform.
    pub fn java_offers(&self) -> Result<Vec<RuntimeOffer>> {
        let http = Http::new()?;
        Ok(mlc_runtime::offers(&http)?)
    }

    /// Download a Mojang runtime into the launcher's own `java/` directory.
    pub fn install_java_runtime(
        &self,
        component: &str,
        progress: &(dyn Fn(RuntimeEvent) + Send + Sync),
    ) -> Result<InstalledRuntime> {
        let http = Http::new()?;
        let home = self.java_dir().join(sanitize_name(component));
        Ok(mlc_runtime::install(&http, &home, component, &mut |event| {
            progress(event)
        })?)
    }

    /// Fetch a loader profile and check that it is safe to install.
    fn loader_profile(
        &self,
        http: &Http,
        game: &str,
        kind: LoaderKind,
        wanted: Option<&str>,
    ) -> Result<(String, Vec<u8>)> {
        let versions = http.loader_versions(kind, game)?;
        let chosen = match wanted {
            Some(wanted) => versions
                .iter()
                .find(|entry| entry.version == wanted)
                .with_context(|| format!("{kind} {wanted} is not published for {game}"))?,
            None => versions
                .iter()
                .find(|entry| entry.stable)
                .or_else(|| versions.first())
                .with_context(|| format!("no {kind} build is published for {game}"))?,
        };
        let profile = http.loader_profile(kind, game, &chosen.version)?;
        let id = profile.json.id.clone();
        validate_name(&id)?;
        if profile.json.inherits_from.as_deref() != Some(game) {
            bail!("{kind} profile {id} does not inherit from {game}");
        }
        Ok((id, profile.bytes))
    }

    /// Mods found in the instance's `mods` directory.
    pub fn mods(&self, name: &str) -> Result<Vec<mlc_instance::mods::ModInfo>> {
        let instance = self.load_instance(name)?;
        let dir = mlc_instance::mods::mods_dir(&instance.game_dir(&self.instance_dir(name)?));
        Ok(mlc_instance::mods::scan(&dir)?)
    }

    /// Enable or disable one mod file and return the refreshed list.
    pub fn set_mod_enabled(&self, name: &str, file: &str, enabled: bool) -> Result<Vec<mlc_instance::mods::ModInfo>> {
        let instance = self.load_instance(name)?;
        let dir = mlc_instance::mods::mods_dir(&instance.game_dir(&self.instance_dir(name)?));
        if file.contains('/') || file.contains('\\') || file == ".." {
            bail!("invalid mod file name: {file}");
        }
        let path = dir.join(file);
        if !path.is_file() {
            bail!("mod {file} is not installed in {}", dir.display());
        }
        mlc_instance::mods::set_enabled(&path, enabled)?;
        Ok(mlc_instance::mods::scan(&dir)?)
    }

    /// Game version and mod loader of an instance, derived from its version chain.
    pub fn environment(&self, name: &str) -> Result<VersionEnvironment> {
        let instance = self.load_instance(name)?;
        let layout = instance.layout(&self.root);
        let chain = self.load_chain(&layout, &instance.version_id)?;
        Ok(environment_from_chain(&instance.version_id, &chain))
    }

    /// Search Modrinth for mods that fit the instance.
    pub fn search_mods(&self, name: &str, query: &str, limit: u32, offset: u32) -> Result<ModSearchPage> {
        self.search_projects(name, ProjectKind::Mod, query, limit, offset)
    }

    /// Search Modrinth for projects of `kind` that fit the instance. Resource
    /// packs and shaders ignore the loader.
    pub fn search_projects(
        &self,
        name: &str,
        kind: ProjectKind,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<ModSearchPage> {
        let environment = self.environment(name)?;
        let loader = match kind {
            ProjectKind::Mod => environment
                .loader
                .clone()
                .with_context(|| format!("instance {name} has no mod loader; install Fabric or Quilt first"))?,
            ProjectKind::ResourcePack | ProjectKind::Shader => String::new(),
        };
        let filter = if loader.is_empty() {
            Filter::any_loader(&environment.game_version)
        } else {
            Filter::new(&environment.game_version, &loader)
        };
        let http = Http::new()?;
        let mut page = Modrinth::new(&http).search(query, &filter, kind, limit, offset)?;
        let installed = self.installed_ids(name, kind)?;
        for hit in &mut page.hits {
            hit.installed = mlc_modrinth::matches_project(&hit.slug, &installed)
                || mlc_modrinth::matches_project(&hit.project_id, &installed);
        }
        Ok(ModSearchPage {
            game_version: environment.game_version,
            loader,
            hits: page.hits,
            total_hits: page.total_hits,
            offset: page.offset,
            limit: page.limit,
        })
    }

    /// Metadata ids of the mods already in the instance's `mods` directory.
    fn installed_ids(&self, name: &str, kind: ProjectKind) -> Result<Vec<String>> {
        let instance = self.load_instance(name)?;
        let game_dir = instance.game_dir(&self.instance_dir(name)?);
        if kind == ProjectKind::Mod {
            let dir = mlc_instance::mods::mods_dir(&game_dir);
            return Ok(mlc_instance::mods::scan(&dir)?
                .into_iter()
                .map(|module| module.id)
                .collect());
        }
        Ok(content_files(&game_dir.join(kind.dir()))
            .iter()
            .map(|file| file_stem(file))
            .collect())
    }

    /// Install projects (and, for mods, their required dependencies) into the
    /// directory that belongs to `kind`.
    pub fn install_projects(
        &self,
        name: &str,
        kind: ProjectKind,
        projects: &[String],
        progress: &(dyn Fn(mlc_modrinth::InstallEvent) + Send + Sync),
    ) -> Result<Vec<InstalledMod>> {
        let instance = self.load_instance(name)?;
        let environment = self.environment(name)?;
        let loader = match kind {
            ProjectKind::Mod => environment
                .loader
                .clone()
                .with_context(|| format!("instance {name} has no mod loader; install Fabric or Quilt first"))?,
            ProjectKind::ResourcePack | ProjectKind::Shader => String::new(),
        };
        let game_dir = instance.game_dir(&self.instance_dir(name)?);
        let target_dir = match kind {
            ProjectKind::Mod => mlc_instance::mods::mods_dir(&game_dir),
            _ => game_dir.join(kind.dir()),
        };
        let filter = if loader.is_empty() {
            Filter::any_loader(&environment.game_version)
        } else {
            Filter::new(&environment.game_version, &loader)
        };
        let installed = self.installed_ids(name, kind)?;
        let http = Http::new()?;
        Ok(
            Modrinth::new(&http).install(&target_dir, projects, &installed, &filter, kind, &mut |event| {
                progress(event)
            })?,
        )
    }

    /// Install Modrinth mods and their required dependencies.
    pub fn install_mods(
        &self,
        name: &str,
        projects: &[String],
        progress: &(dyn Fn(mlc_modrinth::InstallEvent) + Send + Sync),
    ) -> Result<Vec<InstalledMod>> {
        self.install_projects(name, ProjectKind::Mod, projects, progress)
    }

    /// Jars of an instance with their sha1, plus the filter updates must match.
    fn local_mods(&self, name: &str) -> Result<(PathBuf, Vec<LocalMod>, Filter)> {
        let instance = self.load_instance(name)?;
        let environment = self.environment(name)?;
        let loader = environment
            .loader
            .clone()
            .with_context(|| format!("instance {name} has no mod loader; install Fabric or Quilt first"))?;
        let dir = mlc_instance::mods::mods_dir(&instance.game_dir(&self.instance_dir(name)?));
        let locals = mlc_instance::mods::scan(&dir)?
            .into_iter()
            .filter_map(|entry| {
                let sha1 = mlc_store::sha1_file(&dir.join(&entry.file)).ok()?;
                Some(LocalMod {
                    file: entry.file,
                    sha1,
                    name: entry.name,
                    version: entry.version,
                })
            })
            .collect();
        Ok((dir, locals, Filter::new(environment.game_version, loader)))
    }

    /// Newer Modrinth builds of the instance's mods. Jars dropped in by hand
    /// and jars Modrinth never published are simply not reported.
    pub fn check_mod_updates(&self, name: &str) -> Result<Vec<ModUpdate>> {
        let (_, locals, filter) = self.local_mods(name)?;
        if locals.is_empty() {
            return Ok(Vec::new());
        }
        let http = Http::new()?;
        Ok(Modrinth::new(&http).updates(&locals, &filter)?)
    }

    /// Replace outdated jars, all of them unless `files` names specific ones.
    pub fn update_mods(
        &self,
        name: &str,
        files: &[String],
        progress: &(dyn Fn(mlc_modrinth::InstallEvent) + Send + Sync),
    ) -> Result<Vec<InstalledMod>> {
        let selected: Vec<ModUpdate> = self
            .check_mod_updates(name)?
            .into_iter()
            .filter(|update| files.is_empty() || files.iter().any(|file| file == &update.file))
            .collect();
        if selected.is_empty() {
            return Ok(Vec::new());
        }
        let (mods_dir, _, _) = self.local_mods(name)?;
        let http = Http::new()?;
        let modrinth = Modrinth::new(&http);
        let mut applied = Vec::new();
        for update in &selected {
            applied.push(modrinth.apply_update(&mods_dir, update, &mut |event| progress(event))?);
        }
        Ok(applied)
    }

    pub fn java_list(&self) -> Vec<JavaView> {
        self.java_installs()
            .into_iter()
            .map(|install| JavaView {
                path: install.path,
                major: install.major,
                version: install.version,
                vendor: install.vendor,
            })
            .collect()
    }

    /// Files of one content kind an instance has installed.
    pub fn content(&self, name: &str, kind: ProjectKind) -> Result<Vec<ContentFile>> {
        let instance = self.load_instance(name)?;
        let game_dir = instance.game_dir(&self.instance_dir(name)?);
        let dir = game_dir.join(kind.dir());
        Ok(content_files(&dir)
            .into_iter()
            .map(|file| {
                let bytes = fs::metadata(dir.join(&file)).map(|meta| meta.len()).unwrap_or(0);
                ContentFile { file, bytes }
            })
            .collect())
    }
}

/// A file in `resourcepacks/` or `shaderpacks/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentFile {
    pub file: String,
    pub bytes: u64,
}

/// Name of the pack an instance was installed from, read from its copy of the
/// index.
fn modpack_name(instance_dir: &Path) -> Option<String> {
    let bytes = fs::read(instance_dir.join(PACK_FILE)).ok()?;
    let index: PackIndex = serde_json::from_slice(&bytes).ok()?;
    let name = index.name.trim();
    if !name.is_empty() {
        return Some(name.to_string());
    }
    let version_id = index.version_id.trim();
    (!version_id.is_empty()).then(|| version_id.to_string())
}

/// Derive the game version and loader from a resolved version chain (child
/// first, vanilla last).
pub fn environment_from_chain(version_id: &str, chain: &[VersionJson]) -> VersionEnvironment {
    let game_version = chain
        .last()
        .map(|version| version.id.clone())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| version_id.to_string());
    let loader = chain
        .iter()
        .flat_map(|version| version.libraries.iter())
        .find_map(|library| {
            let name = MavenName::parse(&library.name)?;
            match (name.group.as_str(), name.artifact.as_str()) {
                ("net.fabricmc", "fabric-loader") => Some("fabric"),
                ("org.quiltmc", "quilt-loader") => Some("quilt"),
                ("net.minecraftforge", "forge") => Some("forge"),
                ("net.neoforged", "neoforge") => Some("neoforge"),
                _ => None,
            }
            .map(str::to_string)
        });
    VersionEnvironment { game_version, loader }
}

/// Files in a content directory such as `resourcepacks/`.
fn content_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    files.sort();
    files
}

/// File name without its extensions, comparable with a Modrinth slug.
fn file_stem(file: &str) -> String {
    let name = file.strip_suffix(".disabled").unwrap_or(file);
    name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name).to_string()
}

/// Instance names become directory names, so they must stay boring.
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(|ch| ch.is_control())
    {
        bail!("invalid instance name: {name}");
    }
    Ok(())
}

pub fn sanitize_name(value: &str) -> String {
    let name: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    if name.is_empty() { "instance".to_string() } else { name }
}

pub fn list_instances(launcher: &Launcher) -> Result<Vec<Instance>> {
    let dir = launcher.instances_dir();
    let mut instances = Vec::new();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(instances);
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        if let Ok(instance) = Instance::load(&entry.path()) {
            instances.push(instance);
        }
    }
    instances.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(instances)
}

/// Newest file in `<instance>/logs`, so the UI can offer "last log".
pub fn newest_log(instance_dir: &Path) -> Option<PathBuf> {
    let dir = instance_dir.join("logs");
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
            continue;
        };
        if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
            newest = Some((modified, path));
        }
    }
    newest.map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_directory_traversal() {
        assert!(validate_name("../escape").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("").is_err());
        assert!(validate_name("1.20.1").is_ok());
    }

    #[test]
    fn sanitizes_version_ids() {
        assert_eq!(sanitize_name("1.20.1"), "1.20.1");
        assert_eq!(sanitize_name("24w14a (test)"), "24w14a--test-");
    }

    fn version_with_library(id: &str, name: &str) -> VersionJson {
        VersionJson {
            id: id.to_string(),
            libraries: vec![mlc_model::Library {
                name: name.to_string(),
                ..mlc_model::Library::default()
            }],
            ..VersionJson::default()
        }
    }

    #[test]
    fn detects_game_version_and_loader_from_the_chain() {
        let vanilla = version_with_library("1.20.1", "com.mojang:authlib:4.0.43");
        let fabric = version_with_library("fabric-loader-0.19.5-1.20.1", "net.fabricmc:fabric-loader:0.19.5");
        let environment = environment_from_chain("fabric-loader-0.19.5-1.20.1", &[fabric, vanilla]);
        assert_eq!(environment.game_version, "1.20.1");
        assert_eq!(environment.loader.as_deref(), Some("fabric"));

        let vanilla = version_with_library("1.20.1", "com.mojang:authlib:4.0.43");
        let environment = environment_from_chain("1.20.1", &[vanilla]);
        assert_eq!(environment.game_version, "1.20.1");
        assert_eq!(environment.loader, None);
    }

    #[test]
    fn loader_instances_are_named_after_the_loader() {
        assert_eq!(InstallRequest::new("1.20.1").instance_name(), "1.20.1");
        assert_eq!(
            InstallRequest::new("1.20.1")
                .with_loader(LoaderKind::Fabric, None)
                .instance_name(),
            "1.20.1-fabric"
        );
        assert_eq!(
            InstallRequest::new("1.20.1")
                .with_loader(LoaderKind::Quilt, Some("0.24.0".to_string()))
                .instance_name(),
            "1.20.1-quilt"
        );
    }
}
