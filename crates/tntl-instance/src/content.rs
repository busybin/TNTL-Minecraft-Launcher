//! Resource packs and shaders: which files exist and which ones the game has
//! switched on.
//!
//! Resource packs live in `options.txt` (`resourcePacks`, a JSON array of
//! `file/<name>` entries). Shaders are owned by the shader mod: Iris keeps the
//! active pack in `config/iris.properties` (`shaderPack`, `enableShaders`),
//! OptiFine in `optionsshaders.txt` (`shaderPack`, `OFF` when disabled).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use tntl_store::{StoreError, atomic_write};

pub const OPTIONS_FILE: &str = "options.txt";
pub const IRIS_CONFIG: &str = "config/iris.properties";
pub const OPTIFINE_CONFIG: &str = "optionsshaders.txt";

#[derive(Debug, Error)]
pub enum ContentError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("cannot write the skin resource pack: {0}")]
    Zip(String),
    #[error("shaders cannot be switched: neither Iris nor OptiFine is installed in this instance")]
    NoShaderLoader,
}

fn io_error(path: &Path, source: io::Error) -> ContentError {
    ContentError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// File names in a content directory, sorted. A missing directory is empty.
pub fn list(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files: Vec<String> = entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            path.is_file() || path.is_dir()
        })
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| !name.starts_with('.'))
        .collect();
    files.sort();
    Ok(files)
}

/// Resource packs the game has enabled, without the `file/` prefix.
pub fn enabled_resource_packs(game_dir: &Path) -> Result<Vec<String>, ContentError> {
    let options = Options::load(&game_dir.join(OPTIONS_FILE))?;
    Ok(pack_entries(&options)
        .iter()
        .map(|entry| entry.strip_prefix("file/").unwrap_or(entry).to_string())
        .collect())
}

/// Switch one resource pack on or off. The game must not be running: it writes
/// `options.txt` back on exit.
pub fn set_resource_pack(game_dir: &Path, file: &str, enabled: bool) -> Result<(), ContentError> {
    let path = game_dir.join(OPTIONS_FILE);
    let mut options = Options::load(&path)?;
    let mut packs = pack_entries(&options);
    packs.retain(|entry| entry.strip_prefix("file/").unwrap_or(entry) != file);
    if enabled {
        // Vanilla is the base layer; keep the game from ending up with no pack.
        if !packs.iter().any(|entry| entry == "vanilla") {
            packs.insert(0, "vanilla".to_string());
        }
        packs.push(format!("file/{file}"));
    }
    let value = serde_json::to_string(&packs).unwrap_or_else(|_| "[]".to_string());
    options.set("resourcePacks", &value);
    options.save(&path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShaderBackend {
    Iris,
    OptiFine,
}

fn mod_named(game_dir: &Path, needle: &str) -> bool {
    let mods = game_dir.join("mods");
    let Ok(entries) = fs::read_dir(mods) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.ends_with(".jar") {
            return false;
        }
        // Match the first token only: `spider-iris-fix.jar` is not Iris.
        name.trim_end_matches(".jar")
            .split(['-', '_', '.'])
            .next()
            .is_some_and(|token| token == needle)
    })
}

/// Which shader mod owns the shader settings. Iris wins when both are present.
fn shader_backend(game_dir: &Path) -> Option<ShaderBackend> {
    if game_dir.join(IRIS_CONFIG).is_file() || mod_named(game_dir, "iris") {
        return Some(ShaderBackend::Iris);
    }
    if game_dir.join(OPTIFINE_CONFIG).is_file() || mod_named(game_dir, "optifine") {
        return Some(ShaderBackend::OptiFine);
    }
    None
}

/// Shader packs the game can switch without help: Iris or OptiFine has to be
/// installed.
pub fn shaders_supported(game_dir: &Path) -> bool {
    shader_backend(game_dir).is_some()
}

/// Shader pack the shader mod has active, if any.
pub fn active_shader(game_dir: &Path) -> Result<Option<String>, ContentError> {
    match shader_backend(game_dir) {
        Some(ShaderBackend::Iris) => {
            let path = game_dir.join(IRIS_CONFIG);
            if !path.is_file() {
                return Ok(None);
            }
            let properties = Properties::load(&path)?;
            if properties.get("enableShaders").is_some_and(|value| value == "false") {
                return Ok(None);
            }
            Ok(properties
                .get("shaderPack")
                .map(str::trim)
                .filter(|name| !name.is_empty() && *name != "(internal)")
                .map(ToString::to_string))
        }
        Some(ShaderBackend::OptiFine) => {
            let path = game_dir.join(OPTIFINE_CONFIG);
            if !path.is_file() {
                return Ok(None);
            }
            let properties = Properties::load(&path)?;
            Ok(properties
                .get("shaderPack")
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("off"))
                .map(ToString::to_string))
        }
        None => Ok(None),
    }
}

/// Switch one shader pack on, or turn shaders off.
pub fn set_shader(game_dir: &Path, file: &str, enabled: bool) -> Result<(), ContentError> {
    match shader_backend(game_dir) {
        Some(ShaderBackend::Iris) => {
            let path = game_dir.join(IRIS_CONFIG);
            let mut properties = Properties::load(&path)?;
            if enabled {
                properties.set("shaderPack", file);
                properties.set("enableShaders", "true");
            } else {
                properties.set("shaderPack", "");
                properties.set("enableShaders", "false");
            }
            properties.save(&path)
        }
        Some(ShaderBackend::OptiFine) => {
            let path = game_dir.join(OPTIFINE_CONFIG);
            let mut properties = Properties::load(&path)?;
            properties.set("shaderPack", if enabled { file } else { "OFF" });
            properties.save(&path)
        }
        None => Err(ContentError::NoShaderLoader),
    }
}

/// Name of the generated pack that paints an offline skin over the default one.
pub const SKIN_PACK: &str = "tntl-skin.zip";

/// Write `png` over the default player skin through a resource pack and switch
/// it on. Offline accounts have no Mojang-signed skin, so this is the only way
/// their own skin shows up in single-player.
pub fn apply_default_skin(
    game_dir: &Path,
    game_version: &str,
    png: &[u8],
    _slim: bool,
) -> Result<PathBuf, ContentError> {
    let dir = game_dir.join("resourcepacks");
    fs::create_dir_all(&dir).map_err(|error| io_error(&dir, error))?;
    let path = dir.join(SKIN_PACK);
    let temporary = dir.join(format!("{SKIN_PACK}.part"));
    let file = fs::File::create(&temporary).map_err(|error| io_error(&temporary, error))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    use std::io::Write;
    // `supported_formats` only exists from 1.20.2; older versions compare
    // `pack_format` directly, so it has to match the game.
    let meta = format!(
        r#"{{"pack":{{"pack_format":{},"supported_formats":{{"min_inclusive":15,"max_inclusive":99}},"description":"Launcher skin"}}}}"#,
        pack_format(game_version)
    );
    zip.start_file("pack.mcmeta", options)
        .map_err(|error| ContentError::Zip(error.to_string()))?;
    zip.write_all(meta.as_bytes())
        .map_err(|error| io_error(&temporary, error))?;
    // 1.19.3+ picks one of nine default profiles by UUID, so every default
    // skin has to be replaced or the player may still get `makena`. Older
    // versions read the flat steve/alex paths.
    let mut entries: Vec<String> = Vec::new();
    for model in ["wide", "slim"] {
        for name in ["steve", "alex", "ari", "efe", "kai", "makena", "noor", "sunny", "zuri"] {
            entries.push(format!("entity/player/{model}/{name}.png"));
        }
    }
    for name in ["steve", "alex"] {
        entries.push(format!("entity/{name}.png"));
    }
    for entry in entries {
        zip.start_file(format!("assets/minecraft/textures/{entry}"), options)
            .map_err(|error| ContentError::Zip(error.to_string()))?;
        zip.write_all(png).map_err(|error| io_error(&temporary, error))?;
    }
    zip.finish().map_err(|error| ContentError::Zip(error.to_string()))?;
    fs::rename(&temporary, &path).map_err(|error| io_error(&path, error))?;
    set_resource_pack(game_dir, SKIN_PACK, true)?;
    Ok(path)
}

/// Resource pack format for a game version. From 1.20.2 the `supported_formats`
/// range is honoured, so 15 covers everything newer.
fn pack_format(game_version: &str) -> u32 {
    let mut parts = game_version.trim().split('.');
    let (Some(major), Some(minor)) = (
        parts.next().and_then(|part| part.parse::<u32>().ok()),
        parts.next().and_then(|part| part.parse::<u32>().ok()),
    ) else {
        return 15;
    };
    let patch = parts.next().and_then(|part| part.parse::<u32>().ok()).unwrap_or(0);
    match (major, minor, patch) {
        (1, 0..=8, _) => 1,
        (1, 9..=10, _) => 2,
        (1, 11..=12, _) => 3,
        (1, 13..=14, _) => 4,
        (1, 15, _) | (1, 16, 0..=1) => 5,
        (1, 16, _) => 6,
        (1, 17, _) => 7,
        (1, 18, _) => 8,
        (1, 19, 0..=2) => 9,
        (1, 19, 3) => 12,
        (1, 19, _) => 13,
        _ => 15,
    }
}

/// Drop the generated skin pack again. A no-op when it was never written.
pub fn remove_default_skin(game_dir: &Path) -> Result<(), ContentError> {
    let path = game_dir.join("resourcepacks").join(SKIN_PACK);
    let enabled = enabled_resource_packs(game_dir)?.iter().any(|name| name == SKIN_PACK);
    if path.exists() {
        fs::remove_file(&path).map_err(|error| io_error(&path, error))?;
    }
    if enabled {
        set_resource_pack(game_dir, SKIN_PACK, false)?;
    }
    Ok(())
}

fn pack_entries(options: &Options) -> Vec<String> {
    let raw = options.get("resourcePacks").unwrap_or("[]");
    serde_json::from_str(raw).unwrap_or_default()
}

/// Read a UTF-8 text file, replacing invalid bytes instead of failing. One bad
/// byte in `options.txt` must not make the instance unlaunchable.
fn read_text(path: &Path) -> Result<String, ContentError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(io_error(path, error)),
    };
    Ok(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
    })
}
/// `options.txt`: one `key:value` per line, order preserved.
struct Options {
    lines: Vec<String>,
}

impl Options {
    fn load(path: &Path) -> Result<Self, ContentError> {
        let text = read_text(path)?;
        Ok(Self {
            lines: text.lines().map(ToString::to_string).collect(),
        })
    }

    fn get(&self, key: &str) -> Option<&str> {
        let prefix = format!("{key}:");
        self.lines
            .iter()
            .find_map(|line| line.strip_prefix(&prefix).map(str::trim))
    }

    fn set(&mut self, key: &str, value: &str) {
        let prefix = format!("{key}:");
        let line = format!("{key}:{value}");
        match self.lines.iter().position(|entry| entry.starts_with(&prefix)) {
            Some(index) => self.lines[index] = line,
            None => self.lines.push(line),
        }
    }

    fn save(&self, path: &Path) -> Result<(), ContentError> {
        let mut text = self.lines.join("\n");
        text.push('\n');
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
        }
        atomic_write(path, text.as_bytes())?;
        Ok(())
    }
}

/// `iris.properties`: Java properties, only `key=value` lines are touched.
struct Properties {
    lines: Vec<String>,
}

impl Properties {
    fn load(path: &Path) -> Result<Self, ContentError> {
        let text = read_text(path)?;
        Ok(Self {
            lines: text.lines().map(ToString::to_string).collect(),
        })
    }

    fn get(&self, key: &str) -> Option<&str> {
        let prefix = format!("{key}=");
        self.lines
            .iter()
            .find_map(|line| line.strip_prefix(&prefix).map(str::trim))
    }

    fn set(&mut self, key: &str, value: &str) {
        let prefix = format!("{key}=");
        let line = format!("{key}={value}");
        match self.lines.iter().position(|entry| entry.starts_with(&prefix)) {
            Some(index) => self.lines[index] = line,
            None => self.lines.push(line),
        }
    }

    fn save(&self, path: &Path) -> Result<(), ContentError> {
        let mut text = self.lines.join("\n");
        text.push('\n');
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
        }
        atomic_write(path, text.as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tntl-content-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn toggles_resource_packs_and_keeps_other_options() {
        let dir = temp_dir("packs");
        fs::write(
            dir.join(OPTIONS_FILE),
            "version:3955\nresourcePacks:[\"vanilla\"]\nfov:0.0\n",
        )
        .unwrap();

        set_resource_pack(&dir, "Better Grass.zip", true).unwrap();
        let options = fs::read_to_string(dir.join(OPTIONS_FILE)).unwrap();
        assert!(options.contains(r#"resourcePacks:["vanilla","file/Better Grass.zip"]"#));
        assert!(options.contains("fov:0.0"));
        assert_eq!(enabled_resource_packs(&dir).unwrap(), ["vanilla", "Better Grass.zip"]);

        set_resource_pack(&dir, "Better Grass.zip", false).unwrap();
        assert_eq!(enabled_resource_packs(&dir).unwrap(), ["vanilla"]);
        let options = fs::read_to_string(dir.join(OPTIONS_FILE)).unwrap();
        assert!(options.contains("version:3955"));
        assert!(options.contains("fov:0.0"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn creates_options_when_the_game_never_ran() {
        let dir = temp_dir("fresh");
        set_resource_pack(&dir, "pack.zip", true).unwrap();
        let options = fs::read_to_string(dir.join(OPTIONS_FILE)).unwrap();
        assert_eq!(options, "resourcePacks:[\"vanilla\",\"file/pack.zip\"]\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shaders_need_iris() {
        let dir = temp_dir("shaders");
        assert!(!shaders_supported(&dir));
        assert!(set_shader(&dir, "bsl.zip", true).is_err());

        fs::create_dir_all(dir.join("config")).unwrap();
        fs::write(dir.join(IRIS_CONFIG), "shaderPack=\nenableShaders=true\n").unwrap();
        assert!(shaders_supported(&dir));
        assert_eq!(active_shader(&dir).unwrap(), None);

        set_shader(&dir, "BSL v8.zip", true).unwrap();
        assert_eq!(active_shader(&dir).unwrap().as_deref(), Some("BSL v8.zip"));
        let properties = fs::read_to_string(dir.join(IRIS_CONFIG)).unwrap();
        assert!(properties.contains("shaderPack=BSL v8.zip"));
        assert!(properties.contains("enableShaders=true"));

        set_shader(&dir, "BSL v8.zip", false).unwrap();
        assert_eq!(active_shader(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn optifine_shaders_use_their_own_file() {
        let dir = temp_dir("optifine");
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("mods/random-mod.jar"), b"jar").unwrap();
        assert!(!shaders_supported(&dir));

        fs::write(dir.join("mods/OptiFine_1.20.1_HD_U_I5.jar"), b"jar").unwrap();
        assert!(shaders_supported(&dir));
        assert_eq!(active_shader(&dir).unwrap(), None);

        set_shader(&dir, "ComplementaryReimagined_r5.2.zip", true).unwrap();
        let properties = fs::read_to_string(dir.join(OPTIFINE_CONFIG)).unwrap();
        assert!(properties.contains("shaderPack=ComplementaryReimagined_r5.2.zip"));
        assert_eq!(
            active_shader(&dir).unwrap().as_deref(),
            Some("ComplementaryReimagined_r5.2.zip")
        );

        // Other OptiFine options must survive a toggle.
        fs::write(
            dir.join(OPTIFINE_CONFIG),
            "shadowQuality=1\nshaderPack=ComplementaryReimagined_r5.2.zip\n",
        )
        .unwrap();
        set_shader(&dir, "ComplementaryReimagined_r5.2.zip", false).unwrap();
        let properties = fs::read_to_string(dir.join(OPTIFINE_CONFIG)).unwrap();
        assert!(properties.contains("shaderPack=OFF"));
        assert!(properties.contains("shadowQuality=1"));
        assert_eq!(active_shader(&dir).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn iris_wins_when_both_shader_mods_are_installed() {
        let dir = temp_dir("both-shaders");
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join(IRIS_CONFIG), "shaderPack=\nenableShaders=true\n").unwrap();
        fs::write(dir.join("mods/OptiFine_1.20.1_HD_U_I5.jar"), b"jar").unwrap();

        set_shader(&dir, "BSL v8.zip", true).unwrap();
        assert!(
            fs::read_to_string(dir.join(IRIS_CONFIG))
                .unwrap()
                .contains("shaderPack=BSL v8.zip")
        );
        assert!(!dir.join(OPTIFINE_CONFIG).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_directory_lists_nothing() {
        let dir = temp_dir("missing");
        assert!(list(&dir.join("resourcepacks")).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn skin_pack_format_follows_the_game_version() {
        assert_eq!(pack_format("1.8.9"), 1);
        assert_eq!(pack_format("1.12.2"), 3);
        assert_eq!(pack_format("1.16.1"), 5);
        assert_eq!(pack_format("1.16.5"), 6);
        assert_eq!(pack_format("1.18.2"), 8);
        assert_eq!(pack_format("1.19.2"), 9);
        assert_eq!(pack_format("1.19.3"), 12);
        assert_eq!(pack_format("1.19.4"), 13);
        assert_eq!(pack_format("1.20.1"), 15);
        assert_eq!(pack_format("1.21.4"), 15);
        assert_eq!(pack_format("2.0"), 15);
    }
}
