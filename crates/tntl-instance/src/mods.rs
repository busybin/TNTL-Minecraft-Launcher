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
    /// Seconds since the Unix epoch when the file was last changed, 0 if unknown.
    #[serde(default)]
    pub modified: u64,
    /// Required mod ids that no installed jar provides.
    #[serde(default)]
    pub missing_dependencies: Vec<String>,
    /// Every mod id this jar requires, satisfied or not. The union across
    /// enabled jars is the instance's dependency set.
    #[serde(default)]
    pub dependency: Vec<String>,
    /// Another installed jar declares the same mod id.
    #[serde(default)]
    pub duplicate: bool,
}

pub fn mods_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("mods")
}

fn modified_secs(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs())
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
        let meta = entry.metadata().ok();
        let size = meta.as_ref().map(|meta| meta.len()).unwrap_or_default();
        let modified = meta.as_ref().and_then(modified_secs).unwrap_or_default();
        let (metadata, nested) = read_jar(&entry.path());
        let Metadata {
            id,
            name,
            version,
            loader,
            depends,
            mut provides,
        } = metadata;
        provides.extend(nested);
        let fallback = stem.trim_end_matches(".jar").to_string();
        let info = ModInfo {
            id: id.unwrap_or_else(|| fallback.clone()),
            name: name.unwrap_or_else(|| fallback.clone()),
            version: version.unwrap_or_else(|| fallback.clone()),
            loader,
            enabled,
            size,
            modified,
            file,
            missing_dependencies: Vec::new(),
            dependency: Vec::new(),
            duplicate: false,
        };
        mods.push((info, depends, provides));
    }
    let mut counts = std::collections::BTreeMap::new();
    for (info, _, _) in &mods {
        if info.enabled {
            *counts.entry(info.id.clone()).or_insert(0usize) += 1;
        }
    }
    for (info, _, _) in &mut mods {
        info.duplicate = info.enabled && counts.get(&info.id).copied().unwrap_or(0) > 1;
    }
    // Disabled jars count as installed: proposing to download a second copy of
    // a switched-off library would put two jars with the same mod id in `mods/`,
    // which the loader refuses to start with.
    let installed: Vec<String> = mods
        .iter()
        .flat_map(|(info, _, provides)| std::iter::once(info.id.clone()).chain(provides.iter().cloned()))
        .collect();
    let fabric_api = installed.iter().any(|id| id == "fabric-api");
    for (info, depends, _) in &mut mods {
        // Everything this mod requires that the loader itself does not
        // provide: the frontend unions it into "this instance's
        // dependencies", while `missing_dependencies` drives the download hint.
        info.dependency = depends
            .iter()
            .filter(|dependency| sane_id(dependency))
            .cloned()
            .collect();
        info.dependency.sort();
        info.dependency.dedup();
        info.missing_dependencies = info
            .dependency
            .iter()
            .filter(|dependency| !installed.iter().any(|id| id == *dependency))
            .filter(|dependency| !(fabric_api && dependency.starts_with("fabric-")))
            .cloned()
            .collect();
    }
    let mut mods: Vec<ModInfo> = mods.into_iter().map(|(info, _, _)| info).collect();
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
    depends: Vec<String>,
    /// Extra ids the jar satisfies, such as `cloth-config2` from Cloth Config.
    provides: Vec<String>,
}

/// Mod ids the loader itself provides.
const BUILTIN_MODS: &[&str] = &[
    "minecraft",
    "java",
    "fabricloader",
    "fabric-loader",
    "quilt_loader",
    "quilt-loader",
    "forge",
    "neoforge",
    "javafml",
    "lowcodefml",
];

/// Metadata and bundled module ids of one jar. Both live in the same archive,
/// so it is opened once.
fn read_jar(path: &Path) -> (Metadata, Vec<String>) {
    let Ok(file) = fs::File::open(path) else {
        return (Metadata::default(), Vec::new());
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return (Metadata::default(), Vec::new());
    };
    let metadata = read_metadata(&mut archive).unwrap_or_default();
    let nested = read_nested_ids(&mut archive);
    (metadata, nested)
}

fn read_metadata(archive: &mut zip::ZipArchive<fs::File>) -> io::Result<Metadata> {
    if let Some(bytes) = read_entry(archive, "fabric.mod.json")? {
        return Ok(parse_json(&bytes, ModLoader::Fabric, &["id", "name", "version"]));
    }
    if let Some(bytes) = read_entry(archive, "quilt.mod.json")? {
        return Ok(parse_quilt(&bytes));
    }
    for (name, loader) in [
        ("META-INF/neoforge.mods.toml", ModLoader::NeoForge),
        ("META-INF/mods.toml", ModLoader::Forge),
    ] {
        if let Some(bytes) = read_entry(archive, name)? {
            return Ok(parse_mods_toml(&bytes, loader));
        }
    }
    Ok(Metadata::default())
}

/// Ids shipped inside `META-INF/jars/`, so bundled dependencies do not show up
/// as missing.
fn read_nested_ids(archive: &mut zip::ZipArchive<fs::File>) -> Vec<String> {
    const MAX_JAR: u64 = 16 * 1024 * 1024;
    let names: Vec<String> = (0..archive.len())
        .filter_map(|index| archive.by_index(index).ok().map(|entry| entry.name().to_string()))
        .filter(|name| name.starts_with("META-INF/jars/") && name.ends_with(".jar"))
        .collect();
    let mut ids = Vec::new();
    for name in names.iter().take(256) {
        let Ok(entry) = archive.by_name(name) else {
            continue;
        };
        if entry.size() > MAX_JAR {
            continue;
        }
        let mut bytes = Vec::new();
        if entry.take(MAX_JAR).read_to_end(&mut bytes).is_err() {
            continue;
        }
        let Ok(mut nested) = zip::ZipArchive::new(io::Cursor::new(bytes)) else {
            continue;
        };
        for candidate in ["fabric.mod.json", "quilt.mod.json", "META-INF/mods.toml"] {
            let Ok(entry) = nested.by_name(candidate) else {
                continue;
            };
            if entry.size() > 1024 * 1024 {
                continue;
            }
            let mut body = Vec::new();
            if entry.take(1024 * 1024).read_to_end(&mut body).is_err() {
                continue;
            }
            let metadata = match candidate {
                "fabric.mod.json" => parse_json(&body, ModLoader::Fabric, &["id", "name", "version"]),
                "quilt.mod.json" => parse_quilt(&body),
                _ => parse_mods_toml(&body, ModLoader::Forge),
            };
            ids.extend(metadata.id);
            ids.extend(metadata.provides);
            break;
        }
    }
    ids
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
        depends: value
            .get("depends")
            .and_then(|depends| depends.as_object())
            .map(|depends| {
                depends
                    .keys()
                    .filter(|id| !BUILTIN_MODS.contains(&id.as_str()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        provides: provides(value.get("provides")),
    }
}

/// `provides` is an array of ids, or of objects that carry an `id`.
fn provides(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|value| value.as_array())
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().or_else(|| entry.get("id").and_then(|id| id.as_str())))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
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
        depends: loader["depends"]
            .as_array()
            .map(|depends| {
                depends
                    .iter()
                    .filter_map(|entry| {
                        let id = entry.as_str().or_else(|| entry.get("id").and_then(|id| id.as_str()))?;
                        (!BUILTIN_MODS.contains(&id)).then(|| id.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default(),
        provides: provides(loader.get("provides")),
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
    let mut dependency: Option<Dependency> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            if let Some(dep) = dependency.take() {
                dep.push_into(&mut metadata.depends);
            }
            if line.starts_with("[[dependencies.") {
                dependency = Some(Dependency::default());
                inside = false;
            } else {
                inside = line == "[[mods]]";
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = toml_value(value);
        if let Some(dep) = dependency.as_mut() {
            match key {
                "modId" => dep.mod_id = Some(value),
                "mandatory" => dep.mandatory = value.eq_ignore_ascii_case("true"),
                "type" => dep.kind = Some(value),
                "side" => dep.side = Some(value),
                _ => {}
            }
            continue;
        }
        if !inside || value.is_empty() {
            continue;
        }
        match key {
            "modId" => metadata.id = Some(value),
            "displayName" => metadata.name = Some(value),
            "version" => metadata.version = Some(value),
            _ => {}
        }
    }
    if let Some(dep) = dependency {
        dep.push_into(&mut metadata.depends);
    }
    metadata.depends.sort();
    metadata.depends.dedup();
    metadata
}

struct Dependency {
    mod_id: Option<String>,
    mandatory: bool,
    kind: Option<String>,
    side: Option<String>,
}

impl Default for Dependency {
    fn default() -> Self {
        Self {
            mod_id: None,
            mandatory: true,
            kind: None,
            side: None,
        }
    }
}

impl Dependency {
    /// Only client-side required dependencies are useful for the missing-mod
    /// warning. Incompatible and server-only entries never need a download.
    fn push_into(self, depends: &mut Vec<String>) {
        let Some(id) = self.mod_id else {
            return;
        };
        let incompatible = self.kind.as_deref() == Some("incompatible");
        let server_only = self.side.as_deref() == Some("SERVER");
        if self.mandatory && !incompatible && !server_only && !BUILTIN_MODS.contains(&id.as_str()) {
            depends.push(id);
        }
    }
}

fn toml_value(value: &str) -> String {
    let value = value.trim();
    // A quoted value may be followed by an inline comment, e.g.
    // `modId="forge" #mandatory`. Stop at the quote that closes the value;
    // everything after it is a comment. Splitting on `#` would have kept the
    // quote inside the id ("forge" #mandatory) and turned the loader itself
    // into a missing dependency.
    if let Some(rest) = value.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return rest[..end].to_string();
    }
    let unquoted = match value.split_once('#') {
        Some((head, _)) => head.trim(),
        _ => value,
    };
    unquoted.trim_matches('"').trim().to_string()
}

/// A dependency id that a loader can ever resolve: letters, digits and the
/// separators used by real mods.
fn sane_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tntl-mods-{tag}-{}", std::process::id()));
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
    fn mods_toml_inline_comments_stay_out_of_ids() {
        // A quoted value with a trailing `#comment` used to produce the id
        // `forge" #mandatory`, so the loader itself showed up as a missing
        // dependency and the deps button looked up Modrinth for it.
        let toml = br#"
[[dependencies."generator"]]
modId="forge"
mandatory=true
versionRange="[41,)"

[[dependencies."generator"]]
modId="woodenhopper" #mandatory
versionRange="[1.6,)"
"#;
        let metadata = parse_mods_toml(toml, ModLoader::Forge);
        assert_eq!(metadata.depends, vec!["woodenhopper"]);
    }

    #[test]
    fn reports_missing_dependencies() {
        let dir = temp_dir("deps");
        write_zip(
            &dir.join("mods/lib.jar"),
            &[(
                "fabric.mod.json",
                r#"{"id":"lib","name":"Lib","version":"1","provides":["lib-alias"]}"#,
            )],
        );
        write_zip(
            &dir.join("mods/example.jar"),
            &[(
                "fabric.mod.json",
                r#"{"id":"example","name":"Example","version":"1","depends":{"lib":">=1","lib-alias":"*","minecraft":"*","fabricloader":">=0.14","absent":"*"}}"#,
            )],
        );
        let mods = scan(&dir.join("mods")).unwrap();
        let example = mods.iter().find(|entry| entry.id == "example").unwrap();
        assert_eq!(example.missing_dependencies, vec!["absent"]);
        let lib = mods.iter().find(|entry| entry.id == "lib").unwrap();
        assert!(lib.missing_dependencies.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ignores_dependencies_bundled_inside_the_jar() {
        let dir = temp_dir("nested");
        let mut inner = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        inner.start_file("fabric.mod.json", options).unwrap();
        inner.write_all(br#"{"id":"spruceui"}"#).unwrap();
        let nested = inner.finish().unwrap().into_inner();

        let path = dir.join("mods/example.jar");
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", options).unwrap();
        zip.write_all(br#"{"id":"example","depends":{"spruceui":"*"}}"#)
            .unwrap();
        zip.start_file("META-INF/jars/spruceui.jar", options).unwrap();
        zip.write_all(&nested).unwrap();
        zip.finish().unwrap();

        let mods = scan(&dir.join("mods")).unwrap();
        assert!(mods[0].missing_dependencies.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_directory_is_empty() {
        let dir = temp_dir("missing");
        fs::remove_dir_all(&dir).unwrap();
        assert!(scan(&dir).unwrap().is_empty());
    }

    #[test]
    fn reads_forge_dependencies() {
        let dir = temp_dir("forgedeps");
        write_zip(
            &dir.join("mods/example.jar"),
            &[(
                "META-INF/mods.toml",
                "modLoader=\"javafml\"\n[[mods]]\nmodId=\"example\"\nversion=\"1\"\n\
                 [[dependencies.example]]\nmodId=\"lib\"\nmandatory=true\ntype=\"required\"\nside=\"BOTH\"\n\
                 [[dependencies.example]]\nmodId=\"absent\"\nmandatory=true\ntype=\"required\"\nside=\"BOTH\"\n\
                 [[dependencies.example]]\nmodId=\"optional-lib\"\nmandatory=false\ntype=\"optional\"\n\
                 [[dependencies.example]]\nmodId=\"forge\"\nmandatory=true\ntype=\"required\"\n",
            )],
        );
        write_zip(
            &dir.join("mods/lib.jar"),
            &[("META-INF/mods.toml", "[[mods]]\nmodId=\"lib\"\n")],
        );
        let mods = scan(&dir.join("mods")).unwrap();
        let example = mods.iter().find(|entry| entry.id == "example").unwrap();
        assert_eq!(example.missing_dependencies, vec!["absent"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn marks_duplicate_mod_ids() {
        let dir = temp_dir("duplicate");
        write_zip(
            &dir.join("mods/example-1.jar"),
            &[("fabric.mod.json", r#"{"id":"example","version":"1"}"#)],
        );
        write_zip(
            &dir.join("mods/example-2.jar"),
            &[("fabric.mod.json", r#"{"id":"example","version":"2"}"#)],
        );
        let mods = scan(&dir.join("mods")).unwrap();
        assert_eq!(mods.len(), 2);
        assert!(mods.iter().all(|entry| entry.duplicate));
        fs::remove_dir_all(dir).unwrap();
    }
}
