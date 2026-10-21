//! Mods in an instance: jar metadata, enable/disable state.
//!
//! Disabling a mod is the launcher convention of renaming `foo.jar` to
//! `foo.jar.disabled`; the loaders ignore anything that is not a `.jar`.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DISABLED_SUFFIX: &str = ".disabled";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModLoader {
    Fabric,
    Quilt,
    Forge,
    NeoForge,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModInfo {
    /// File name as it is on disk, including the `.disabled` suffix.
    pub file: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub loader: ModLoader,
    pub enabled: bool,
    pub size: u64,
}

pub fn mods_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("mods")
}

/// Every jar in `dir` that looks like a mod. A missing directory is empty.
pub fn scan(dir: &Path) -> io::Result<Vec<ModInfo>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut mods = Vec::new();
    for entry in entries.flatten() {
        if !entry.path().is_file() {
            continue;
        }
        let file = entry.file_name().to_string_lossy().to_string();
        let (stem, enabled) = split_enabled(&file);
        if !stem.ends_with(".jar") {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or_default();
        let metadata = read_metadata(&entry.path()).unwrap_or_default();
        let fallback = stem.trim_end_matches(".jar").to_string();
        mods.push(ModInfo {
            id: metadata.id.unwrap_or_else(|| fallback.clone()),
            name: metadata.name.unwrap_or_else(|| fallback.clone()),
            version: metadata.version.unwrap_or_else(|| fallback.clone()),
            loader: metadata.loader,
            enabled,
            size,
            file,
        });
    }
    mods.sort_by_key(|entry| entry.name.to_lowercase());
    Ok(mods)
}

/// `foo.jar.disabled` -> (`foo.jar`, false); `foo.jar` -> (`foo.jar`, true).
pub fn split_enabled(file: &str) -> (String, bool) {
    match file.strip_suffix(DISABLED_SUFFIX) {
        Some(stem) => (stem.to_string(), false),
        None => (file.to_string(), true),
    }
}

/// Rename a jar to switch it on or off. Returns the new path.
pub fn set_enabled(path: &Path, enabled: bool) -> io::Result<PathBuf> {
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "mod path has no file name"))?;
    let (stem, is_enabled) = split_enabled(&file);
    if is_enabled == enabled {
        return Ok(path.to_path_buf());
    }
    let target = if enabled {
        path.with_file_name(stem)
    } else {
        path.with_file_name(format!("{stem}{DISABLED_SUFFIX}"))
    };
    if target.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", target.display()),
        ));
    }
    fs::rename(path, &target)?;
    Ok(target)
}

#[derive(Default)]
struct Metadata {
    id: Option<String>,
    name: Option<String>,
    version: Option<String>,
    loader: ModLoader,
}

fn read_metadata(path: &Path) -> io::Result<Metadata> {
    let file = fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    if let Some(bytes) = read_entry(&mut archive, "fabric.mod.json")? {
        return Ok(parse_json(&bytes, ModLoader::Fabric, &["id", "name", "version"]));
    }
    if let Some(bytes) = read_entry(&mut archive, "quilt.mod.json")? {
        return Ok(parse_quilt(&bytes));
    }
    for (name, loader) in [
        ("META-INF/neoforge.mods.toml", ModLoader::NeoForge),
        ("META-INF/mods.toml", ModLoader::Forge),
    ] {
        if let Some(bytes) = read_entry(&mut archive, name)? {
            return Ok(parse_mods_toml(&bytes, loader));
        }
    }
    Ok(Metadata::default())
}

fn read_entry(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> io::Result<Option<Vec<u8>>> {
    let entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
    };
    if entry.size() > 1024 * 1024 {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    entry
        .take(1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(Some(bytes))
}

fn parse_json(bytes: &[u8], loader: ModLoader, keys: &[&str]) -> Metadata {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Metadata {
            loader,
            ..Metadata::default()
        };
    };
    let field = |key: &str| {
        value
            .get(key)
            .and_then(|value| value.as_str())
            .filter(|text| !text.is_empty() && !text.contains("${file.jarVersion}"))
            .map(ToString::to_string)
    };
    Metadata {
        id: field(keys[0]),
        name: field(keys[1]),
        version: field(keys[2]),
        loader,
    }
}

/// `quilt.mod.json` nests the same information under `quilt_loader`.
fn parse_quilt(bytes: &[u8]) -> Metadata {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Metadata {
            loader: ModLoader::Quilt,
            ..Metadata::default()
        };
    };
    let loader = &value["quilt_loader"];
    let text = |value: &serde_json::Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty() && !text.contains("${file.jarVersion}"))
            .map(ToString::to_string)
    };
    Metadata {
        id: text(&loader["id"]),
        name: text(&loader["metadata"]["name"]).or_else(|| text(&loader["id"])),
        version: text(&loader["version"]),
        loader: ModLoader::Quilt,
    }
}

/// Forge and NeoForge keep mod metadata in a TOML file. Only the first
/// `[[mods]]` table is needed, so a full TOML parser is overkill.
fn parse_mods_toml(bytes: &[u8], loader: ModLoader) -> Metadata {
    let text = String::from_utf8_lossy(bytes);
    let mut metadata = Metadata {
        loader,
        ..Metadata::default()
    };
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[[mods]]";
            continue;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').to_string();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "modId" => metadata.id = Some(value),
            "displayName" => metadata.name = Some(value),
            "version" => metadata.version = Some(value),
            _ => {}
        }
    }
    metadata
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mlc-mods-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("mods")).unwrap();
        dir
    }

    fn write_zip(path: &Path, entries: &[(&str, &str)]) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn reads_fabric_metadata() {
        let dir = temp_dir("fabric");
        write_zip(
            &dir.join("mods/example.jar"),
            &[(
                "fabric.mod.json",
                r#"{"id":"example","name":"Example Mod","version":"1.2.3"}"#,
            )],
        );
        let mods = scan(&dir.join("mods")).unwrap();
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].id, "example");
        assert_eq!(mods[0].name, "Example Mod");
        assert_eq!(mods[0].version, "1.2.3");
        assert_eq!(mods[0].loader, ModLoader::Fabric);
        assert!(mods[0].enabled);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_quilt_metadata() {
        let dir = temp_dir("quilt");
        write_zip(
            &dir.join("mods/example.jar"),
            &[(
                "quilt.mod.json",
                r#"{"quilt_loader":{"id":"example","version":"2.0.0","metadata":{"name":"Quilt Example"}}}"#,
            )],
        );
        let mods = scan(&dir.join("mods")).unwrap();
        assert_eq!(mods[0].id, "example");
        assert_eq!(mods[0].name, "Quilt Example");
        assert_eq!(mods[0].loader, ModLoader::Quilt);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_forge_metadata() {
        let dir = temp_dir("forge");
        write_zip(
            &dir.join("mods/example.jar"),
            &[(
                "META-INF/mods.toml",
                "modLoader=\"javafml\"\n[[mods]]\nmodId=\"example\"\ndisplayName=\"Forge Example\"\nversion=\"3.1\"\n",
            )],
        );
        let mods = scan(&dir.join("mods")).unwrap();
        assert_eq!(mods[0].id, "example");
        assert_eq!(mods[0].name, "Forge Example");
        assert_eq!(mods[0].version, "3.1");
        assert_eq!(mods[0].loader, ModLoader::Forge);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn falls_back_to_the_file_name() {
        let dir = temp_dir("plain");
        write_zip(&dir.join("mods/some-mod-1.0.jar"), &[("pack.mcmeta", "{}")]);
        let mods = scan(&dir.join("mods")).unwrap();
        assert_eq!(mods[0].id, "some-mod-1.0");
        assert_eq!(mods[0].name, "some-mod-1.0");
        assert_eq!(mods[0].loader, ModLoader::Unknown);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn toggling_renames_the_file() {
        let dir = temp_dir("toggle");
        let jar = dir.join("mods/example.jar");
        write_zip(&jar, &[("fabric.mod.json", r#"{"id":"example"}"#)]);

        let disabled = set_enabled(&jar, false).unwrap();
        assert_eq!(disabled.file_name().unwrap(), "example.jar.disabled");
        assert!(disabled.exists());
        let mods = scan(&dir.join("mods")).unwrap();
        assert_eq!(mods.len(), 1);
        assert!(!mods[0].enabled);
        assert_eq!(mods[0].file, "example.jar.disabled");

        let enabled = set_enabled(&disabled, true).unwrap();
        assert_eq!(enabled.file_name().unwrap(), "example.jar");
        assert!(scan(&dir.join("mods")).unwrap()[0].enabled);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_directory_is_empty() {
        let dir = temp_dir("missing");
        fs::remove_dir_all(&dir).unwrap();
        assert!(scan(&dir).unwrap().is_empty());
    }
}
