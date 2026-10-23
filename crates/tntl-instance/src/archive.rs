//! Whole-instance zip archives.
//!
//! Export keeps everything a user needs to move an instance to another
//! machine: `instance.json`, the game directory, mods, configs and saves.
//! Regenerable or launcher-local data (`natives/`, `logs/`, `crash-reports/`,
//! world backups) is skipped.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zip::write::SimpleFileOptions;

use crate::INSTANCE_FILE;

const SKIP: &[&str] = &["natives", "logs", "crash-reports", "backups"];

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("zip error: {0}")]
    Zip(String),
    #[error("{0} is not an instance directory")]
    NotAnInstance(PathBuf),
    #[error("archive does not contain {INSTANCE_FILE}")]
    NoInstanceFile,
    #[error("archive entry escapes the instance directory: {0}")]
    UnsafeEntry(String),
    #[error("invalid instance name: {0}")]
    InvalidName(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveReport {
    pub path: PathBuf,
    pub files: usize,
    pub bytes: u64,
}

fn io_err(path: &Path, source: io::Error) -> ArchiveError {
    ArchiveError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Write `instance_dir` as a zip archive at `target`.
pub fn export(instance_dir: &Path, target: &Path) -> Result<ArchiveReport, ArchiveError> {
    if !instance_dir.join(INSTANCE_FILE).is_file() {
        return Err(ArchiveError::NotAnInstance(instance_dir.to_path_buf()));
    }
    let temporary = target.with_extension("zip.part");
    let file = File::create(&temporary).map_err(|error| io_err(&temporary, error))?;
    let mut zip = zip::ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut stack = vec![instance_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|error| io_err(&dir, error))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|error| io_err(&path, error))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            let relative = path
                .strip_prefix(instance_dir)
                .map_err(|_| ArchiveError::UnsafeEntry(path.display().to_string()))?;
            let top = relative.components().next().and_then(|part| match part {
                Component::Normal(name) => name.to_str(),
                _ => None,
            });
            if meta.is_dir() {
                if !top.is_some_and(|name| SKIP.contains(&name)) {
                    stack.push(path);
                }
                continue;
            }
            zip.start_file(slash(relative), options)
                .map_err(|error| ArchiveError::Zip(error.to_string()))?;
            let mut input = File::open(&path).map_err(|error| io_err(&path, error))?;
            io::copy(&mut input, &mut zip).map_err(|error| io_err(&path, error))?;
            files += 1;
            bytes += meta.len();
        }
    }
    zip.finish().map_err(|error| ArchiveError::Zip(error.to_string()))?;
    fs::rename(&temporary, target).map_err(|error| io_err(target, error))?;
    Ok(ArchiveReport {
        path: target.to_path_buf(),
        files,
        bytes,
    })
}

/// Extract an archive into `instances_dir/name` and return the new directory.
pub fn import(archive: &Path, instances_dir: &Path, name: &str) -> Result<PathBuf, ArchiveError> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(ArchiveError::InvalidName(name.to_string()));
    }
    let file = File::open(archive).map_err(|error| io_err(archive, error))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| ArchiveError::Zip(error.to_string()))?;

    let mut prefix: Option<String> = None;
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|error| ArchiveError::Zip(error.to_string()))?;
        let entry_name = entry.name().trim_end_matches('/').to_string();
        if entry_name == INSTANCE_FILE {
            prefix = Some(String::new());
            break;
        }
        if let Some(dir) = entry_name.strip_suffix(&format!("/{INSTANCE_FILE}")) {
            if dir.contains('/') {
                return Err(ArchiveError::Zip(format!("{INSTANCE_FILE} is nested too deep")));
            }
            prefix = Some(format!("{dir}/"));
            break;
        }
    }
    let prefix = prefix.ok_or(ArchiveError::NoInstanceFile)?;

    let target = instances_dir.join(name);
    if target.exists() {
        return Err(ArchiveError::Io {
            path: target,
            source: io::Error::new(io::ErrorKind::AlreadyExists, "instance directory already exists"),
        });
    }
    fs::create_dir_all(&target).map_err(|error| io_err(&target, error))?;

    let result = extract(&mut zip, &prefix, &target);
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&target);
        return Err(error);
    }
    Ok(target)
}

fn extract(zip: &mut zip::ZipArchive<File>, prefix: &str, target: &Path) -> Result<(), ArchiveError> {
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| ArchiveError::Zip(error.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let Some(relative) = name.strip_prefix(prefix) else {
            continue;
        };
        let path = PathBuf::from(relative);
        if path.as_os_str().is_empty() || path.components().any(|part| !matches!(part, Component::Normal(_))) {
            return Err(ArchiveError::UnsafeEntry(name));
        }
        let destination = target.join(&path);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| io_err(parent, error))?;
        }
        let mut output = File::create(&destination).map_err(|error| io_err(&destination, error))?;
        io::copy(&mut entry, &mut output).map_err(|error| io_err(&destination, error))?;
    }
    Ok(())
}

fn slash(path: &Path) -> String {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tntl-archive-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trips_an_instance() {
        let dir = temp_dir("round");
        let source = dir.join("instances/Test");
        fs::create_dir_all(source.join("minecraft/saves/world")).unwrap();
        fs::create_dir_all(source.join("natives")).unwrap();
        fs::create_dir_all(source.join("logs")).unwrap();
        fs::write(source.join("instance.json"), r#"{"name":"Test","version_id":"1.20.1"}"#).unwrap();
        fs::write(source.join("minecraft/saves/world/level.dat"), b"nbt").unwrap();
        fs::write(source.join("logs/latest.log"), b"noise").unwrap();
        fs::write(source.join("natives/lib.so"), b"so").unwrap();

        let archive = dir.join("Test.zip");
        let report = export(&source, &archive).unwrap();
        assert_eq!(report.files, 2);

        let target = dir.join("imported");
        fs::create_dir_all(&target).unwrap();
        let imported = import(&archive, &target, "Test").unwrap();
        assert!(imported.join("instance.json").is_file());
        assert!(imported.join("minecraft/saves/world/level.dat").is_file());
        assert!(!imported.join("logs").exists());
        assert!(!imported.join("natives").exists());

        assert!(import(&archive, &target, "Test").is_err());
        assert!(import(&archive, &target, "../escape").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_a_single_top_level_directory() {
        let dir = temp_dir("nested");
        let archive = dir.join("Pack.zip");
        let file = File::create(&archive).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        use std::io::Write;
        zip.start_file("Pack/instance.json", options).unwrap();
        zip.write_all(br#"{"name":"Pack","version_id":"1.20.1"}"#).unwrap();
        zip.start_file("Pack/minecraft/options.txt", options).unwrap();
        zip.write_all(b"lang:en_us\n").unwrap();
        zip.finish().unwrap();

        let target = dir.join("imported");
        fs::create_dir_all(&target).unwrap();
        let imported = import(&archive, &target, "Pack").unwrap();
        assert!(imported.join("instance.json").is_file());
        assert!(imported.join("minecraft/options.txt").is_file());
        fs::remove_dir_all(dir).unwrap();
    }
}
