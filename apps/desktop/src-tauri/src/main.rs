//! Desktop shell: Tauri commands over the `tntl-app` service layer.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

mod store;
mod update_apply;

use serde::Serialize;
use tauri::{Emitter, Manager, State};
use tntl_app::{InstalledMod, InstalledVersion, InstanceView, JavaView, Launcher, ModSearchPage, VersionView};
use tntl_instance::Instance;
use tntl_launch::{GameHandle, GameProcess, LaunchOptions};
use tntl_instance::launch_history::LaunchOutcome;
use tntl_resolve::{MissingKind, VerifyMode};
use tntl_source::InstallEvent;

struct AppState {
    /// The launcher data directory; the header lets the user switch it.
    root: Mutex<PathBuf>,
    /// False until the user picked a data directory in the first-run guide.
    configured: std::sync::atomic::AtomicBool,
    game: Mutex<Option<RunningGame>>,
    /// One launch at a time: two Play clicks used to spawn two games.
    launching: std::sync::atomic::AtomicBool,
    /// Set by the frontend once it has mounted. The watchdog uses it to tell a
    /// slow first paint from a dead WebView.
    frontend_ready: std::sync::atomic::AtomicBool,
    /// A bisect owns the instance and launches several games in a row.
    bisect_running: Arc<AtomicBool>,
    bisect_cancel: Arc<AtomicBool>,
}

struct RunningGame {
    name: String,
    /// Imported instances can share a game directory, so the guard compares
    /// this instead of the name alone.
    game_dir: PathBuf,
    handle: GameHandle,
}

/// Progress payloads carry the operation that produced them. Two commands can
/// run at once (a repair while a loader installs), and without the tag the
/// install page would show the other one's stage.
fn emit_tagged<T: Serialize>(app: &tauri::AppHandle, channel: &str, job: &str, event: &T) {
    let _ = app.emit(channel, serde_json::json!({ "job": job, "event": event }));
}

#[derive(Serialize)]
struct Bootstrap {
    root: String,
    /// `std::env::consts::OS`. The instance editor hides the GPU picker on
    /// platforms where a screen and its renderer are never split.
    os: &'static str,
    instances: Vec<InstanceView>,
    installed_versions: Vec<String>,
    java: Vec<JavaView>,
    accounts: tntl_app::AccountsResponse,
}

#[derive(Serialize)]
struct RootsResponse {
    current: String,
    roots: Vec<String>,
}

#[derive(Clone, Serialize)]
struct InstallDone {
    version: String,
    downloaded: usize,
    skipped: usize,
    bytes: u64,
    /// Instance registered with the install, when one was requested.
    instance: Option<String>,
}

#[derive(Clone, Serialize)]
struct GameExit {
    instance: String,
    exit_code: Option<i32>,
    duration_ms: u128,
    crash: Option<CrashInfo>,
}

#[derive(Clone, Serialize)]
struct CrashInfo {
    kind: String,
    summary: String,
    hints: Vec<String>,
}

fn state_launcher(state: &State<'_, AppState>) -> Launcher {
    let root = state.root.lock().unwrap_or_else(|poison| poison.into_inner()).clone();
    Launcher::from_root(Some(root))
}

/// The game rewrites instance files on exit, so edits wait until it is gone.
fn ensure_stopped(state: &State<'_, AppState>, name: &str) -> Result<(), String> {
    let running = state.game.lock().unwrap_or_else(|poison| poison.into_inner());
    let Some(game) = running.as_ref() else {
        return Ok(());
    };
    if game.name == name {
        return Err(format!("instance {name} is running; close the game before editing it"));
    }
    let launcher = state_launcher(state);
    let shared_game_dir = match (launcher.instance_dir(name), launcher.load_instance(name)) {
        (Ok(dir), Ok(instance)) => instance.game_dir(&dir) == game.game_dir,
        _ => false,
    };
    if shared_game_dir {
        return Err(format!(
            "instance {name} shares its game directory with the running instance {}; close the game first",
            game.name
        ));
    }
    Ok(())
}

#[tauri::command]
fn roots(state: State<'_, AppState>) -> RootsResponse {
    let current = state
        .root
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .display()
        .to_string();
    let config = store::load_roots();
    RootsResponse {
        roots: config.roots,
        current,
    }
}

/// A data directory the user picked or created. Returns what the directory is
/// so the frontend can route a game directory to the import dialog instead of
/// switching to it.
#[tauri::command]
async fn path_info(path: String) -> store::PathInfo {
    // `canonicalize`/`read_dir` on a sleeping UNC path blocks for the network
    // timeout; never do that on the UI thread.
    tauri::async_runtime::spawn_blocking(move || store::classify(Path::new(&path)))
        .await
        .unwrap_or_else(|_| store::classify(Path::new("")))
}

#[derive(Serialize)]
struct Session {
    /// False until a data directory is chosen.
    configured: bool,
    root: String,
    onboarded: bool,
    /// Old data directory from an earlier build, offered by the guide.
    legacy: Option<String>,
    /// Roots that no longer exist, so the UI can say so.
    missing: Vec<String>,
}

#[tauri::command]
async fn session(state: State<'_, AppState>) -> Result<Session, String> {
    let configured = state.configured.load(std::sync::atomic::Ordering::Relaxed);
    let root = state
        .root
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .display()
        .to_string();
    let threaded_root = root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bootstrap = store::load_bootstrap();
        let missing = store::load_roots()
            .roots
            .into_iter()
            .filter(|entry| !Path::new(entry).is_dir())
            .collect();
        Ok(Session {
            configured,
            root: threaded_root,
            onboarded: bootstrap.onboarded,
            legacy: store::legacy_root().map(|path| path.display().to_string()),
            missing,
        })
    })
    .await
    .unwrap_or(Ok(Session {
        configured,
        root,
        // A failed read must not claim onboarding is done; let the wizard
        // appear rather than dropping the user into a half-configured app.
        onboarded: false,
        legacy: None,
        missing: Vec::new(),
    }))
}

/// Adopt a directory as the data directory. Refuses another launcher's game
/// directory; those have to go through Import.
#[tauri::command]
async fn choose_data_root(state: State<'_, AppState>, path: String) -> Result<store::PathInfo, String> {
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        return Err("close the running game before switching directories".to_string());
    }
    let (path, info) = tauri::async_runtime::spawn_blocking(move || -> Result<(PathBuf, store::PathInfo), String> {
        let canonical = Path::new(&path).canonicalize().unwrap_or_else(|_| PathBuf::from(&path));
        let path = tntl_store::simplify_path(&canonical);
        // Check the protocol *before* touching the path: `create_dir_all` on a
        // dead UNC share blocks the caller and creates the front-run delay
        // this command is supposed to avoid.
        if is_network_path(&path) {
            return Err(format!(
                "{} is a network path; the data directory (and the account file in it) must be local",
                path.display()
            ));
        }
        if !path.exists() {
            std::fs::create_dir_all(&path).map_err(|error| format!("cannot create {}: {error}", path.display()))?;
        }
        let info = store::classify(&path);
        match info.kind.as_str() {
            "data" | "empty" => {}
            "foreign" => {
                return Err(format!(
                    "{} is not empty and is not a launcher directory; pick an empty folder or use Import",
                    info.path
                ));
            }
            _ => {
                return Err(format!(
                    "{} is a game directory, not a data directory; use Import to add it",
                    info.path
                ));
            }
        }
        if !info.writable {
            return Err(format!("{} is not writable", info.path));
        }
        Ok((path, info))
    })
    .await
    .map_err(message)??;
    let launcher = Launcher::from_root(Some(path.clone()));
    launcher
        .claim_root()
        .map_err(|error| format!("cannot prepare {}: {error:#}", path.display()))?;
    let info_for_store = info.clone();
    let path_for_store = path.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        store::remember_root(&path_for_store)?;
        let mut bootstrap = store::load_bootstrap();
        bootstrap.schema = 2;
        bootstrap.root = Some(info_for_store.path.clone());
        // Leave onboarding for the wizard: marking it here hid the language
        // and theme guide on a fresh install.
        store::save_bootstrap(&bootstrap)
    })
    .await
    .map_err(message)??;
    *state.root.lock().unwrap_or_else(|poison| poison.into_inner()) = path;
    state.configured.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(info)
}

#[tauri::command]
async fn set_root(state: State<'_, AppState>, path: String) -> Result<RootsResponse, String> {
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        return Err("close the running game before switching directories".to_string());
    }
    let (path, info) = tauri::async_runtime::spawn_blocking(move || -> Result<(PathBuf, store::PathInfo), String> {
        let canonical = Path::new(&path).canonicalize().unwrap_or_else(|_| PathBuf::from(&path));
        let path = tntl_store::simplify_path(&canonical);
        if !path.is_dir() {
            return Err(format!("{} is not a directory", path.display()));
        }
        if is_network_path(&path) {
            return Err(format!("{} is a network path; pick a local directory", path.display()));
        }
        let info = store::classify(&path);
        if info.kind != "data" && info.kind != "empty" {
            return Err(format!("{} is not a launcher data directory", info.path));
        }
        Ok((path, info))
    })
    .await
    .map_err(message)??;
    let launcher = Launcher::from_root(Some(path.clone()));
    launcher
        .claim_root()
        .map_err(|error| format!("cannot prepare {}: {error:#}", path.display()))?;
    let info_for_store = info.clone();
    let path_for_store = path.clone();
    let roots = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<String>, String> {
        store::remember_root(&path_for_store)?;
        let mut bootstrap = store::load_bootstrap();
        bootstrap.root = Some(info_for_store.path.clone());
        store::save_bootstrap(&bootstrap)?;
        Ok(store::load_roots().roots)
    })
    .await
    .map_err(message)??;
    *state.root.lock().unwrap_or_else(|poison| poison.into_inner()) = path;
    state.configured.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(RootsResponse {
        current: info.path,
        roots,
    })
}

/// Remove a directory from the list. The directory itself is never touched.
#[tauri::command]
async fn forget_root(state: State<'_, AppState>, path: String) -> Result<RootsResponse, String> {
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        return Err("close the running game before changing directories".to_string());
    }
    let path_for_store = path.clone();
    let config = tauri::async_runtime::spawn_blocking(move || store::forget_root(&path_for_store))
        .await
        .map_err(message)??;
    let configured = state.configured.load(std::sync::atomic::Ordering::Relaxed);
    let mut current = state
        .root
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .display()
        .to_string();
    if !configured || current == tntl_store::simplify_path(Path::new(&path)).display().to_string() {
        // Do not silently move the user somewhere else: the guide asks again.
        if let Some(next) = config.roots.iter().find(|entry| Path::new(entry).is_dir()).cloned() {
            // Remember the directory we hand over to, or the next start would
            // read the pointer we just removed and go back there.
            let next_path = PathBuf::from(&next);
            let _ = store::remember_root(&next_path);
            let mut bootstrap = store::load_bootstrap();
            bootstrap.schema = 2;
            bootstrap.root = Some(next.clone());
            let _ = store::save_bootstrap(&bootstrap);
            *state.root.lock().unwrap_or_else(|poison| poison.into_inner()) = next_path;
            state.configured.store(true, std::sync::atomic::Ordering::Relaxed);
            current = next;
        } else {
            *state.root.lock().unwrap_or_else(|poison| poison.into_inner()) = store::unconfigured_root();
            state.configured.store(false, std::sync::atomic::Ordering::Relaxed);
            let mut bootstrap = store::load_bootstrap();
            bootstrap.root = None;
            bootstrap.onboarded = false;
            let _ = store::save_bootstrap(&bootstrap);
            current = store::unconfigured_root().display().to_string();
        }
    }
    Ok(RootsResponse {
        roots: config.roots,
        current,
    })
}

/// One-time migration of the settings an older build wrote. Instances are kept.
#[tauri::command]
async fn migrate_legacy(state: State<'_, AppState>) -> Result<store::MigrationReport, String> {
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        return Err("close the running game before migrating".to_string());
    }
    let Some(root) = store::legacy_root() else {
        return Err("no old data directory found".to_string());
    };
    let report = tauri::async_runtime::spawn_blocking(move || store::migrate_legacy(&root))
        .await
        .map_err(|error| error.to_string())??;
    let path = PathBuf::from(&report.root);
    *state.root.lock().unwrap_or_else(|poison| poison.into_inner()) = path;
    state.configured.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(report)
}

/// Result of registering several versions at once: `failures` names the ones
/// that were ticked but not added, so the UI cannot report "imported N" while
/// silently dropping some.
#[derive(Serialize)]
struct ImportReport {
    added: Vec<String>,
    failures: Vec<String>,
}

/// Register versions from an existing game directory, all at once. Nothing is
/// copied and nothing is overwritten.
#[tauri::command]
async fn import_added_path(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    versions: Vec<String>,
) -> Result<ImportReport, String> {
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        return Err("close the running game before adding instances".to_string());
    }
    let launcher = state_launcher(&state);
    let path = PathBuf::from(path);
    let job = "import".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = tntl_source::cancel::begin();
        let progress = |event: InstallEvent| emit_tagged(&app, "install-progress", &job, &event);
        if path.join("mmc-pack.json").is_file() || path.join("instances").is_dir() {
            let instance = launcher
                .import_prism_instance(&path, None, &progress)
                .map_err(message)?;
            return Ok(ImportReport {
                added: vec![instance.name],
                failures: Vec::new(),
            });
        }
        let scan = launcher.import_candidates(&path).map_err(message)?;
        // Pointing at `versions/<id>` means that one version, not all of them.
        let picked: Vec<String> = if !versions.is_empty() {
            versions
        } else if let Some(picked) = scan.picked.clone() {
            vec![picked]
        } else {
            scan.versions.iter().map(|candidate| candidate.id.clone()).collect()
        };
        if picked.is_empty() {
            return Err("no version directory to register was found".to_string());
        }
        let mut added = Vec::new();
        let mut failures: Vec<String> = Vec::new();
        for id in picked {
            // Reuse the existing importer so the game-dir detection and the
            // version-isolation rules stay in one place.
            match launcher.import_instance(&path, None, Some(&id), &progress) {
                Ok(instance) => added.push(instance.name),
                Err(error) => failures.push(format!("{id}: {error:#}")),
            }
        }
        if added.is_empty() && !failures.is_empty() {
            return Err(failures.join("; "));
        }
        Ok(ImportReport { added, failures })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        Ok(Bootstrap {
            root: launcher.root.display().to_string(),
            os: std::env::consts::OS,
            instances: launcher.instance_views().map_err(message)?,
            installed_versions: launcher.installed_versions(),
            java: launcher.java_list(),
            accounts: launcher.accounts().map_err(message)?,
        })
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn list_instances(state: State<'_, AppState>) -> Result<Vec<InstanceView>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.instance_views().map_err(message))
        .await
        .map_err(message)?
}

/// A game directory the user added, with how many instances were found in it.
#[derive(Clone, Serialize)]
struct SourceView {
    path: String,
    available: bool,
    instances: usize,
}

fn source_views(launcher: &Launcher) -> Vec<SourceView> {
    launcher
        .sources()
        .paths
        .into_iter()
        .map(|path| SourceView {
            available: path.is_dir(),
            instances: tntl_app::sources::scan_source(&path).len(),
            path: path.display().to_string(),
        })
        .collect()
}

#[tauri::command]
async fn list_sources(state: State<'_, AppState>) -> Result<Vec<SourceView>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || source_views(&launcher))
        .await
        .map_err(message)
}

/// Register a game directory. The instances inside it join the library on the
/// next list, and each keeps its settings beside its own game files.
#[tauri::command]
async fn add_source(state: State<'_, AppState>, path: String) -> Result<Vec<SourceView>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.add_source(std::path::Path::new(&path)).map_err(message)?;
        Ok(source_views(&launcher))
    })
    .await
    .map_err(message)?
}

/// Remove a game directory from the library; the files stay on disk.
#[tauri::command]
async fn remove_source(state: State<'_, AppState>, path: String) -> Result<Vec<SourceView>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.remove_source(std::path::Path::new(&path)).map_err(message)?;
        Ok(source_views(&launcher))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn list_versions(state: State<'_, AppState>, channel: String) -> Result<Vec<VersionView>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.versions(&channel).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn list_loaders(
    state: State<'_, AppState>,
    game: String,
    loader: String,
) -> Result<Vec<tntl_source::LoaderVersion>, String> {
    let launcher = state_launcher(&state);
    let kind = tntl_source::LoaderKind::from_key(&loader).ok_or_else(|| format!("unknown loader {loader}"))?;
    tauri::async_runtime::spawn_blocking(move || launcher.loader_versions(&game, kind).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn loader_status(state: State<'_, AppState>, name: String) -> Result<tntl_app::LoaderStatus, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.loader_status(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn install_loader(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
    loader: String,
    version: Option<String>,
) -> Result<tntl_app::LoaderStatus, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    let kind = tntl_source::LoaderKind::from_key(&loader).ok_or_else(|| format!("unknown loader {loader}"))?;
    let job = format!("loader:{name}");
    tauri::async_runtime::spawn_blocking(move || {
        let progress = |event: InstallEvent| {
            emit_tagged(&app, "install-progress", &job, &event);
        };
        launcher
            .install_loader(&name, kind, version.as_deref(), &progress)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn remove_loader(state: State<'_, AppState>, name: String) -> Result<tntl_app::LoaderStatus, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.remove_loader(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn check_loader_update(state: State<'_, AppState>, name: String) -> Result<tntl_app::LoaderUpdate, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.check_loader_update(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn install_version(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    version: String,
    assets: bool,
    instance_name: Option<String>,
    loader: Option<String>,
    loader_version: Option<String>,
    game_dir: Option<String>,
) -> Result<(), String> {
    let _cancel = tntl_source::cancel::begin();
    let launcher = state_launcher(&state);
    let mut request = tntl_app::InstallRequest::new(&version);
    request.assets = assets;
    request.instance = instance_name.clone();
    request.game_dir = game_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    if let Some(loader) = loader.as_deref() {
        let kind = tntl_source::LoaderKind::from_key(loader).ok_or_else(|| format!("unknown loader {loader}"))?;
        request.loader = Some(kind);
        request.loader_version = loader_version;
    } else if loader_version.is_some() {
        return Err("a loader version was given without a loader".to_string());
    }
    let job = "install".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = app.emit(
            "install-start",
            serde_json::json!({
                "version": &request.version,
                "loader": request.loader.map(|kind| kind.key()),
                "instance": &request.instance,
            }),
        );
        let progress = |event: InstallEvent| {
            emit_tagged(&app, "install-progress", &job, &event);
        };
        let result = launcher.install(&request, &progress);
        match result {
            Ok(report) => {
                let _ = app.emit(
                    "install-done",
                    InstallDone {
                        version: report.version_id,
                        downloaded: report.downloaded,
                        skipped: report.skipped,
                        bytes: report.bytes,
                        instance: report.instance,
                    },
                );
                Ok(())
            }
            Err(error) => {
                let message = format!("{error:#}");
                let _ = app.emit("install-failed", message.clone());
                // Also fail the promise so the page can offer the matching
                // Java runtime download instead of a bare banner.
                Err(message)
            }
        }
    })
    .await
    .map_err(message)?
}

/// What a zip archive contains: instance, world, modpack, resource pack.
#[tauri::command]
async fn archive_kind(path: String) -> Result<tntl_instance::archive::ArchiveKind, String> {
    tauri::async_runtime::spawn_blocking(move || {
        tntl_instance::archive::kind(std::path::Path::new(&path)).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn modpack_info(path: String) -> Result<tntl_app::ModpackInfo, String> {
    tauri::async_runtime::spawn_blocking(move || tntl_app::modpack_info(std::path::Path::new(&path)).map_err(message))
        .await
        .map_err(message)?
}

#[derive(Clone, Serialize)]
struct RepairDone {
    checked: usize,
    fetched: usize,
    bytes: u64,
    pack: Option<String>,
    /// Set when the loader had to be installed again.
    loader_rebuilt: bool,
}

/// Stop a running download. The install command then fails with "cancelled".
#[tauri::command]
fn cancel_download() {
    tntl_source::cancel::request();
}

#[tauri::command]
async fn repair_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Result<RepairDone, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    let job = format!("repair:{name}");
    tauri::async_runtime::spawn_blocking(move || {
        let report = launcher
            .repair_instance(
                &name,
                &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                },
                &|event| {
                    emit_tagged(&app, "pack-progress", &job, &event);
                },
            )
            .map_err(message)?;
        Ok(RepairDone {
            checked: report.game_downloaded + report.game_skipped + report.pack_downloaded + report.pack_skipped,
            fetched: report.game_downloaded + report.pack_downloaded,
            bytes: report.bytes,
            pack: report.pack,
            loader_rebuilt: report.loader_rebuilt,
        })
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn install_modpack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    instance_name: Option<String>,
) -> Result<tntl_app::ModpackReport, String> {
    let _cancel = tntl_source::cancel::begin();
    let launcher = state_launcher(&state);
    let job = "modpack".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .install_modpack(
                std::path::Path::new(&path),
                instance_name.as_deref(),
                &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                },
                &|event| {
                    emit_tagged(&app, "pack-progress", &job, &event);
                },
            )
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn java_offers(state: State<'_, AppState>) -> Result<Vec<tntl_app::RuntimeOffer>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.java_offers().map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn install_java(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    component: String,
) -> Result<tntl_app::InstalledRuntime, String> {
    let _cancel = tntl_source::cancel::begin();
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .install_java_runtime(&component, &|event| {
                let _ = app.emit("java-progress", &event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
fn create_instance(
    state: State<'_, AppState>,
    name: String,
    version_id: String,
    username: Option<String>,
    max_memory_mb: Option<u32>,
    game_dir: Option<String>,
) -> Result<(), String> {
    let launcher = state_launcher(&state);
    let mut instance = Instance::new(&name, &version_id);
    if let Some(username) = username.filter(|name| !name.trim().is_empty()) {
        instance.username = username;
    }
    if let Some(memory) = max_memory_mb {
        instance.max_memory_mb = Some(memory.clamp(512, 65536));
    }
    let target = game_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    if target.is_some() {
        launcher
            .create_instance_at(&name, &version_id, target.as_deref())
            .map_err(message)?;
    } else {
        launcher.create_instance(&instance).map_err(message)?;
    }
    Ok(())
}

/// Store the memory slider immediately; the page also keeps a save button for
/// the other fields.
#[tauri::command]
fn set_instance_memory(
    state: State<'_, AppState>,
    name: String,
    min_memory_mb: Option<u32>,
    max_memory_mb: Option<u32>,
) -> Result<Instance, String> {
    state_launcher(&state)
        .set_instance_memory(&name, min_memory_mb, max_memory_mb)
        .map_err(message)
}

#[tauri::command]
fn save_instance(state: State<'_, AppState>, instance: Instance) -> Result<(), String> {
    ensure_stopped(&state, &instance.name)?;
    state_launcher(&state).save_instance(&instance).map_err(message)?;
    Ok(())
}

/// Drop the instance's Java override so the launcher picks a matching runtime.
#[tauri::command]
fn clear_instance_java(state: State<'_, AppState>, name: String) -> Result<(), String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    let mut instance = launcher.load_instance(&name).map_err(message)?;
    instance.java = None;
    launcher.save_instance(&instance).map(|_| ()).map_err(message)
}

#[tauri::command]
fn load_instance(state: State<'_, AppState>, name: String) -> Result<Instance, String> {
    state_launcher(&state).load_instance(&name).map_err(message)
}

#[tauri::command]
fn delete_instance(state: State<'_, AppState>, name: String) -> Result<tntl_app::InstanceLocation, String> {
    // Removal from the library only: no file is moved, renamed or deleted.
    ensure_stopped(&state, &name)?;
    state_launcher(&state).unregister(&name).map_err(message)
}

#[tauri::command]
fn installed_versions(state: State<'_, AppState>) -> Vec<InstalledVersion> {
    state_launcher(&state).installed_version_details()
}

#[tauri::command]
fn delete_version(state: State<'_, AppState>, id: String) -> Result<(), String> {
    // Another data directory may hold an instance whose game root is this one.
    let roots = store::load_roots().roots;
    let roots: Vec<PathBuf> = roots.into_iter().map(PathBuf::from).collect();
    state_launcher(&state)
        .delete_version_with_roots(&id, &roots)
        .map_err(message)
}

/// Register a second instance on an installed version without downloading it.
#[tauri::command]
fn create_instance_from_version(
    state: State<'_, AppState>,
    version_id: String,
    name: String,
    game_dir: Option<String>,
) -> Result<String, String> {
    let target = game_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    state_launcher(&state)
        .create_instance_at(&name, &version_id, target.as_deref())
        .map(|dir| dir.display().to_string())
        .map_err(message)
}

#[tauri::command]
fn rename_instance(state: State<'_, AppState>, name: String, new_name: String) -> Result<String, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    launcher
        .rename_instance(&name, &new_name)
        .map(|dir| dir.display().to_string())
        .map_err(message)
}

#[tauri::command]
async fn diagnose_instance(state: State<'_, AppState>, name: String) -> Result<tntl_app::DiagnosticReport, String> {
    let launcher = state_launcher(&state);
    let total = total_memory_mb();
    tauri::async_runtime::spawn_blocking(move || launcher.diagnose_instance(&name, total).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn analyze_log(text: String) -> Result<tntl_doctor::log::LogAnalysis, String> {
    tauri::async_runtime::spawn_blocking(move || tntl_doctor::log::analyze(&text))
        .await
        .map_err(message)
}

#[tauri::command]
async fn list_mods(state: State<'_, AppState>, name: String) -> Result<Vec<tntl_instance::mods::ModInfo>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.mods(&name).map_err(message))
        .await
        .map_err(message)?
}

/// Catalogue tags of the installed mods, for the category filter.
#[tauri::command]
async fn mod_categories(
    state: State<'_, AppState>,
    name: String,
) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.mod_categories(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn mod_problem_ignores(
    state: State<'_, AppState>,
    name: String,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.mod_problem_ignores(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn set_mod_problem_ignored(
    state: State<'_, AppState>,
    name: String,
    id: String,
    kind: String,
    ignored: bool,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .set_mod_problem_ignored(&name, &id, &kind, ignored)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn set_mod_enabled(
    state: State<'_, AppState>,
    name: String,
    file: String,
    enabled: bool,
) -> Result<Vec<tntl_instance::mods::ModInfo>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.set_mod_enabled(&name, &file, enabled).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn remove_mod(
    state: State<'_, AppState>,
    name: String,
    file: String,
) -> Result<Vec<tntl_instance::mods::ModInfo>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.remove_mod(&name, &file).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
fn import_candidates(state: State<'_, AppState>, path: String) -> Result<tntl_app::ImportScan, String> {
    state_launcher(&state)
        .import_candidates(&PathBuf::from(path))
        .map_err(message)
}

#[tauri::command]
async fn import_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    name: Option<String>,
    version: Option<String>,
) -> Result<String, String> {
    let launcher = state_launcher(&state);
    let path = PathBuf::from(path);
    let job = "import".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = tntl_source::cancel::begin();
        if path.join("mmc-pack.json").is_file() || path.join("instances").is_dir() {
            // Prism/MultiMC instances describe their loader, so the version and
            // the loader have to be installed rather than just registered.
            launcher
                .import_prism_instance(&path, name.as_deref(), &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                })
                .map(|instance| instance.name)
        } else {
            launcher
                .import_instance(&path, name.as_deref(), version.as_deref(), &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                })
                .map(|instance| instance.name)
        }
        .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn search_mods(
    state: State<'_, AppState>,
    instance: String,
    query: String,
    sort: String,
    limit: u32,
    offset: u32,
) -> Result<ModSearchPage, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .search_mods(&instance, &query, &sort, limit, offset)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn install_mods(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
    projects: Vec<String>,
) -> Result<Vec<InstalledMod>, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .install_mods(&instance, &projects, None, &|event| {
                let _ = app.emit("mod-progress", event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn install_missing_deps(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
) -> Result<tntl_app::MissingDepsReport, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .install_missing_dependencies(&instance, &|event| {
                let _ = app.emit("mod-progress", event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn fix_dependency_versions(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
) -> Result<tntl_app::DependencyFixReport, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .fix_dependency_versions(&instance, &|event| {
                let _ = app.emit("mod-progress", event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn list_content(
    state: State<'_, AppState>,
    name: String,
    kind: String,
) -> Result<tntl_app::ContentListing, String> {
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.content(&name, kind).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn set_content_enabled(
    state: State<'_, AppState>,
    name: String,
    kind: String,
    file: String,
    enabled: bool,
) -> Result<tntl_app::ContentListing, String> {
    ensure_stopped(&state, &name)?;
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .set_content_enabled(&name, kind, &file, enabled)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn move_resource_pack(
    state: State<'_, AppState>,
    name: String,
    file: String,
    up: bool,
) -> Result<tntl_app::ContentListing, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.move_resource_pack(&name, &file, up).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn remove_content(
    state: State<'_, AppState>,
    name: String,
    kind: String,
    file: String,
) -> Result<tntl_app::ContentListing, String> {
    ensure_stopped(&state, &name)?;
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.remove_content(&name, kind, &file).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn content_icon(
    state: State<'_, AppState>,
    name: String,
    kind: String,
    file: String,
) -> Result<tauri::ipc::Response, String> {
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = launcher.content_icon(&name, kind, &file).map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn mod_icon(
    state: State<'_, AppState>,
    name: String,
    file: String,
) -> Result<tauri::ipc::Response, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = launcher.mod_icon(&name, &file).map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn world_icon(
    state: State<'_, AppState>,
    name: String,
    world: String,
) -> Result<tauri::ipc::Response, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = launcher.world_icon(&name, &world).map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

/// Images from a catalogue go through the shell: the webview has no proxy and
/// its CSP only allows local and blob sources.
#[tauri::command]
async fn remote_image(state: State<'_, AppState>, url: String) -> Result<tauri::ipc::Response, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = launcher.remote_image(&url).map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn modrinth_categories(
    state: State<'_, AppState>,
    kind: String,
) -> Result<Vec<tntl_app::CategoryView>, String> {
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.modrinth_categories(kind).map_err(message))
        .await
        .map_err(message)?
}

/// Whether a CurseForge key is available from settings or the environment.
/// The frontend used to look at settings only and told key users (env-only)
/// that the source was unavailable.
#[tauri::command]
fn has_curseforge_key(state: State<'_, AppState>) -> bool {
    let stored = state_launcher(&state)
        .settings()
        .curseforge_api_key
        .is_some_and(|key| !key.trim().is_empty());
    stored
        || std::env::var("TNTL_CURSEFORGE_API_KEY")
            .ok()
            .is_some_and(|key| !key.trim().is_empty())
}

#[tauri::command]
async fn curseforge_categories(
    state: State<'_, AppState>,
    kind: String,
) -> Result<Vec<tntl_app::CategoryView>, String> {
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.curseforge_categories(kind).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn search_projects(
    state: State<'_, AppState>,
    instance: String,
    kind: String,
    query: String,
    sort: String,
    source: String,
    game_version: Option<String>,
    category: Option<String>,
    limit: u32,
    offset: u32,
) -> Result<ModSearchPage, String> {
    let launcher = state_launcher(&state);
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let source = tntl_app::ContentSource::from_key(&source).ok_or_else(|| format!("unknown source {source}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .search_projects(
                &instance,
                kind,
                &query,
                &sort,
                limit,
                offset,
                source,
                game_version.as_deref(),
                category.as_deref(),
            )
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn mod_game_versions(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.mod_game_versions().map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn install_projects(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
    kind: String,
    projects: Vec<String>,
    source: String,
    game_version: Option<String>,
) -> Result<Vec<InstalledMod>, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let launcher = state_launcher(&state);
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let source = tntl_app::ContentSource::from_key(&source).ok_or_else(|| format!("unknown source {source}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .install_projects(&instance, kind, &projects, source, game_version.as_deref(), &|event| {
                let _ = app.emit("mod-progress", event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn project_versions(
    state: State<'_, AppState>,
    instance: String,
    kind: String,
    project: String,
) -> Result<Vec<tntl_modrinth::VersionChoice>, String> {
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.project_versions(&instance, kind, &project).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn install_project_version(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
    kind: String,
    project: String,
    version_id: String,
    source: String,
) -> Result<Vec<InstalledMod>, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let source = tntl_app::ContentSource::from_key(&source).ok_or_else(|| format!("unknown source {source}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .install_project_version(&instance, kind, &project, &version_id, source, &|event| {
                let _ = app.emit("mod-progress", event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn check_dependency_updates(
    state: State<'_, AppState>,
    instance: String,
) -> Result<Vec<tntl_app::ModUpdate>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.check_dependency_updates(&instance).map_err(message))
        .await
        .map_err(message)?
}

/// Bands the memory slider draws: green = sane, yellow = squeezes the OS,
/// red = will not run a modern build or would starve the machine.
#[tauri::command]
async fn memory_advice() -> Result<tntl_app::MemoryAdvice, String> {
    Ok(tntl_app::advice_from_total(total_memory_mb()))
}

#[cfg(target_os = "linux")]
fn total_memory_mb() -> Option<u64> {
    tntl_app::system_memory_mb()
}

#[cfg(target_os = "windows")]
fn total_memory_mb() -> Option<u64> {
    use sysinfo::System;
    let mut system = System::new();
    system.refresh_memory();
    Some(system.total_memory() / (1024 * 1024))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn total_memory_mb() -> Option<u64> {
    None
}

#[tauri::command]
async fn check_updates(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
    kind: String,
) -> Result<Vec<tntl_app::ModUpdate>, String> {
    let launcher = state_launcher(&state);
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    let kind_key = kind.key();
    tauri::async_runtime::spawn_blocking(move || {
        let mut progress = |done: usize, total: usize| {
            let _ = app.emit(
                "check-progress",
                serde_json::json!({ "kind": kind_key, "done": done, "total": total }),
            );
        };
        launcher
            .check_updates_with(&instance, kind, &mut progress)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn update_content(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
    kind: String,
    files: Vec<String>,
) -> Result<Vec<InstalledMod>, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let launcher = state_launcher(&state);
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown project kind {kind}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .update_content(&instance, kind, &files, &|event| {
                let _ = app.emit("mod-progress", event);
            })
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn check_pack_update(state: State<'_, AppState>, instance: String) -> Result<tntl_app::PackUpdate, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.check_pack_update(&instance).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn update_pack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance: String,
    version_id: String,
) -> Result<tntl_app::PackUpdateReport, String> {
    let _cancel = tntl_source::cancel::begin();
    ensure_stopped(&state, &instance)?;
    let launcher = state_launcher(&state);
    let job = format!("update:{instance}");
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .update_pack(
                &instance,
                &version_id,
                &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                },
                &|event| {
                    emit_tagged(&app, "pack-progress", &job, &event);
                },
            )
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn set_mods_enabled(
    state: State<'_, AppState>,
    name: String,
    files: Vec<String>,
    enabled: bool,
) -> Result<Vec<tntl_instance::mods::ModInfo>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let desired: BTreeMap<String, bool> =
            files.into_iter().map(|file| (file, enabled)).collect();
        launcher.set_mods_enabled(&name, &desired).map_err(message)?;
        launcher.mods(&name).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn bisect_plan(state: State<'_, AppState>, name: String) -> Result<tntl_app::BisectPlanView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.bisect_plan(&name).map_err(message))
        .await
        .map_err(message)?
}

/// Run the whole bisect on a worker thread. Progress goes out as
/// `bisect-progress`; the command itself returns the final report.
#[tauri::command]
async fn start_bisect(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
    timeout_secs: u64,
) -> Result<tntl_app::BisectReport, String> {
    if state.bisect_running.swap(true, Ordering::SeqCst) {
        return Err("a mod bisect is already running".to_string());
    }
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        state.bisect_running.store(false, Ordering::SeqCst);
        return Err("close the running game before bisecting".to_string());
    }
    if state.launching.load(Ordering::SeqCst) {
        state.bisect_running.store(false, Ordering::SeqCst);
        return Err("the game is already starting".to_string());
    }
    state.bisect_cancel.store(false, Ordering::SeqCst);
    let running = Arc::clone(&state.bisect_running);
    let cancel = Arc::clone(&state.bisect_cancel);
    let launcher = state_launcher(&state);
    let app_for_progress = app.clone();
    let joined = tauri::async_runtime::spawn_blocking(move || {
        let progress = move |event: tntl_app::BisectEvent| {
            let _ = app_for_progress.emit("bisect-progress", &event);
        };
        launcher.bisect_mods(&name, std::time::Duration::from_secs(timeout_secs), &cancel, &progress)
    })
    .await;
    running.store(false, Ordering::SeqCst);
    joined.map_err(message)?.map_err(message)
}

#[tauri::command]
fn stop_bisect(state: State<'_, AppState>) -> Result<(), String> {
    state.bisect_cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
async fn launch_instance(app: tauri::AppHandle, state: State<'_, AppState>, name: String) -> Result<u32, String> {
    {
        let running = state.game.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(game) = running.as_ref() {
            return Err(format!("instance {} is already running", game.name));
        }
    }
    if state.bisect_running.load(Ordering::SeqCst) {
        return Err("a mod bisect is running; stop it before starting the game".to_string());
    }
    if state.launching.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err("another instance is already starting".to_string());
    }
    let launcher = state_launcher(&state);
    let prepared = {
        let app = app.clone();
        let name = name.clone();
        let launcher = launcher.clone();
        tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            // The in-process slot is empty after the launcher restarts, but the
            // game may still be running; the marker catches that case.
            launcher.ensure_not_running(&name).map_err(message)?;
            let instance = launcher.load_instance(&name).map_err(message)?;
            // A new instance has no memory choice yet; guessing one is exactly
            // what the user asked to stop doing.
            if instance.max_memory_mb.is_none() {
                return Err("memory is not set for this instance; set the maximum memory first".to_string());
            }
            launcher.prepare_skin(&name).map_err(message)?;
            let plan = launcher
                .plan_instance(&instance, None, VerifyMode::Exists)
                .map_err(message)?;
            let blocking: Vec<_> = plan.blocking_missing().collect();
            if !blocking.is_empty() {
                if blocking.iter().any(|missing| missing.kind == MissingKind::Java) {
                    let layout = instance.layout(&launcher.root);
                    let required = launcher
                        .load_chain(&layout, &instance.version_id)
                        .map(|chain| launcher.required_java(&chain))
                        .unwrap_or(8);
                    return Err(format!(
                        "no usable Java runtime found; this instance needs Java {required}"
                    ));
                }
                let mut listed: Vec<String> = blocking
                    .iter()
                    .take(6)
                    .map(|missing| missing.path.display().to_string())
                    .collect();
                if blocking.len() > listed.len() {
                    listed.push(format!("(+{} more)", blocking.len() - listed.len()));
                }
                return Err(format!(
                    "instance {name} is incomplete: {} required file(s) missing\n{}\ninstall {} again",
                    blocking.len(),
                    listed.join("\n"),
                    instance.version_id
                ));
            }
            let log_path = launcher
                .instance_dir(&name)
                .map_err(message)?
                .join("logs")
                .join(format!("{}.log", timestamp()));
            let settings = launcher.settings();
            let mut options = LaunchOptions::new(&log_path);
            options.gpu = instance.gpu;
            if settings.quit_on_launch {
                // Nothing reads the pipes once this process is gone, so hand
                // the log file straight to the game.
                options.detach_output = true;
            } else {
                let sink_app = app.clone();
                options.line_sink = Some(std::sync::Arc::new(move |line: &str| {
                    let _ = sink_app.emit("game-line", line.to_string());
                }));
            }
            // Claim the instance with our own pid *before* spawning: another
            // launcher process or the CLI does the same check, and without
            // this both could pass `ensure_not_running` and start two games.
            launcher.claim_running(&name, std::process::id()).map_err(message)?;
            let process = match start_game(&plan, &options) {
                Ok(process) => process,
                Err(error) => {
                    launcher.clear_running(&name);
                    return Err(message(error));
                }
            };
            if let Err(error) = launcher.mark_running(&name, process.id()) {
                // Without a marker a second launch would start a second game;
                // stop this one instead of running unprotected.
                process.handle().kill();
                launcher.clear_running(&name);
                return Err(message(error));
            }
            let game_dir = launcher
                .instance_dir(&name)
                .map(|dir| instance.game_dir(&dir))
                .unwrap_or_default();
            // Snapshot before spawning: the success record must describe the
            // jars that actually ran, not whatever is on disk hours later.
            let mod_snapshot = launcher.mods(&name).ok();
            Ok((process, settings.quit_on_launch, game_dir, mod_snapshot))
        })
        .await
        .map_err(message)
    };
    state.launching.store(false, std::sync::atomic::Ordering::SeqCst);
    let (process, quit_on_launch, game_dir, mod_snapshot) = prepared??;
    let pid = process.id();
    let handle = process.handle();
    {
        let mut running = state.game.lock().unwrap_or_else(|poison| poison.into_inner());
        *running = Some(RunningGame {
            name: name.clone(),
            game_dir,
            handle,
        });
    }

    if quit_on_launch {
        app.exit(0);
        return Ok(pid);
    }

    let exit_app = app.clone();
    std::thread::spawn(move || {
        let exit = match process.wait() {
            Ok(outcome) => GameExit {
                instance: name.clone(),
                exit_code: outcome.exit_code,
                duration_ms: outcome.duration_ms,
                crash: outcome.crash.map(|crash| CrashInfo {
                    kind: format!("{:?}", crash.kind),
                    summary: crash.summary,
                    hints: crash.hints,
                }),
            },
            Err(error) => GameExit {
                instance: name.clone(),
                exit_code: None,
                duration_ms: 0,
                crash: Some(CrashInfo {
                    kind: "LaunchFailure".to_string(),
                    summary: format!("{error:#}"),
                    hints: Vec::new(),
                }),
            },
        };
        if let Some(state) = exit_app.try_state::<AppState>() {
            let launcher = state_launcher(&state);
            launcher.clear_running(&name);
            let _ = launcher.record_playtime(&name, exit.duration_ms);
            if let Some(snapshot) = mod_snapshot.as_ref() {
                let outcome = match (exit.exit_code, exit.crash.as_ref()) {
                    (Some(0), None) => LaunchOutcome::Ok,
                    (_, Some(crash)) if crash.kind == "Terminated" => LaunchOutcome::Unknown,
                    (_, Some(_)) => LaunchOutcome::Crash,
                    _ => LaunchOutcome::Unknown,
                };
                let summary = exit
                    .crash
                    .as_ref()
                    .map(|crash| crash.summary.clone())
                    .unwrap_or_default();
                if let Err(error) = launcher.record_launch(
                    &name,
                    outcome,
                    exit.duration_ms as u64,
                    exit.exit_code,
                    &summary,
                    snapshot,
                ) {
                    eprintln!("cannot record the launch history: {error:#}");
                }
            }
            let mut running = state.game.lock().unwrap_or_else(|poison| poison.into_inner());
            if running.as_ref().is_some_and(|game| game.name == name) {
                *running = None;
            }
        }
        let _ = exit_app.emit("game-exit", exit.clone());
    });
    Ok(pid)
}

fn start_game(plan: &tntl_resolve::LaunchPlan, options: &LaunchOptions) -> anyhow::Result<GameProcess> {
    Ok(tntl_launch::launch(plan, options)?)
}

#[tauri::command]
fn stop_game(state: State<'_, AppState>) -> Result<bool, String> {
    {
        let running = state.game.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(game) = running.as_ref() {
            game.handle.kill();
            return Ok(true);
        }
    }
    // The launcher may have been restarted while the game kept running: the
    // marker is then the only handle, and without it "Stop" did nothing.
    let launcher = state_launcher(&state);
    if let Some((name, _)) = launcher.running_instances().into_iter().next() {
        launcher.stop_running(&name);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
fn running_instance(state: State<'_, AppState>) -> Option<String> {
    {
        let running = state.game.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(game) = running.as_ref() {
            return Some(game.name.clone());
        }
    }
    state_launcher(&state)
        .running_instances()
        .into_iter()
        .next()
        .map(|(name, _)| name)
}

#[tauri::command]
fn read_instance_log(state: State<'_, AppState>, name: String) -> Result<String, String> {
    let launcher = state_launcher(&state);
    let dir = launcher.instance_dir(&name).map_err(message)?;
    match tntl_app::newest_log(&dir) {
        Some(path) => Ok(tntl_launch::read_tail(&path, 128 * 1024)),
        None => Ok(String::new()),
    }
}

#[tauri::command]
async fn list_worlds(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<tntl_instance::worlds::WorldInfo>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.worlds(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn duplicate_world(
    state: State<'_, AppState>,
    name: String,
    world: String,
) -> Result<tntl_instance::worlds::WorldInfo, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.duplicate_world(&name, &world).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn list_world_backups(state: State<'_, AppState>, name: String) -> Result<Vec<tntl_app::WorldBackup>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.world_backups(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn backup_world(state: State<'_, AppState>, name: String, world: String) -> Result<String, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .backup_world(&name, &world)
            .map(|path| path.display().to_string())
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn delete_world(state: State<'_, AppState>, name: String, world: String) -> Result<(), String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.delete_world(&name, &world).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn delete_world_backup(
    state: State<'_, AppState>,
    name: String,
    file: String,
) -> Result<Vec<tntl_app::WorldBackup>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.delete_world_backup(&name, &file).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn trash_entries(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<tntl_store::TrashEntry>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.trash_entries(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn restore_trash(
    state: State<'_, AppState>,
    name: String,
    id: String,
) -> Result<Vec<tntl_store::TrashEntry>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.restore_trash(&name, &id).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn delete_trash(
    state: State<'_, AppState>,
    name: String,
    id: String,
) -> Result<Vec<tntl_store::TrashEntry>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.delete_trash(&name, &id).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn empty_trash(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<tntl_store::TrashEntry>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.empty_trash(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn import_world(
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<tntl_instance::worlds::WorldInfo, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .import_world(&name, std::path::Path::new(&path))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn add_local_mod(
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<Vec<tntl_instance::mods::ModInfo>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .add_local_mod(&name, std::path::Path::new(&path))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn add_local_content(
    state: State<'_, AppState>,
    name: String,
    kind: String,
    path: String,
) -> Result<tntl_app::ContentListing, String> {
    ensure_stopped(&state, &name)?;
    let kind = tntl_app::ProjectKind::from_key(&kind).ok_or_else(|| format!("unknown content kind {kind}"))?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .add_local_content(&name, kind, std::path::Path::new(&path))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn duplicate_instance(state: State<'_, AppState>, name: String, new_name: String) -> Result<String, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .duplicate_instance(&name, &new_name)
            .map(|path| path.display().to_string())
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn export_instance(
    state: State<'_, AppState>,
    name: String,
    path: String,
    pack_name: Option<String>,
    pack_version: String,
) -> Result<tntl_app::ExportReport, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .export_instance(&name, std::path::Path::new(&path), pack_name.as_deref(), &pack_version)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
fn launcher_settings(state: State<'_, AppState>) -> tntl_app::LauncherSettings {
    state_launcher(&state).settings()
}

#[tauri::command]
fn save_launcher_settings(
    state: State<'_, AppState>,
    settings: tntl_app::LauncherSettings,
) -> Result<tntl_app::LauncherSettings, String> {
    state_launcher(&state).save_settings(&settings).map_err(message)
}

#[tauri::command]
async fn set_instance_icon(state: State<'_, AppState>, name: String, path: String) -> Result<String, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .set_instance_icon(&name, std::path::Path::new(&path))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
fn clear_instance_icon(state: State<'_, AppState>, name: String) -> Result<(), String> {
    state_launcher(&state).clear_instance_icon(&name).map_err(message)
}

/// Datapacks of one world, enabled ones first.
#[tauri::command]
async fn list_datapacks(
    state: State<'_, AppState>,
    name: String,
    world: String,
) -> Result<Vec<tntl_app::DatapackInfo>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.datapacks(&name, &world).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
fn set_datapack_enabled(
    state: State<'_, AppState>,
    name: String,
    world: String,
    file: String,
    enabled: bool,
) -> Result<Vec<tntl_app::DatapackInfo>, String> {
    ensure_stopped(&state, &name)?;
    state_launcher(&state)
        .set_datapack_enabled(&name, &world, &file, enabled)
        .map_err(message)
}

#[tauri::command]
async fn add_datapack(
    state: State<'_, AppState>,
    name: String,
    world: String,
    path: String,
) -> Result<Vec<tntl_app::DatapackInfo>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .add_datapack(&name, &world, std::path::Path::new(&path))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn delete_datapack(
    state: State<'_, AppState>,
    name: String,
    world: String,
    file: String,
) -> Result<Vec<tntl_app::DatapackInfo>, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.delete_datapack(&name, &world, &file).map_err(message))
        .await
        .map_err(message)?
}

/// Background image bytes; empty when none is configured.
#[tauri::command]
async fn background_image(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    const MAX_BACKGROUND: u64 = 24 * 1024 * 1024;
    let settings = state_launcher(&state).settings();
    let Some(path) = settings.background else {
        return Ok(tauri::ipc::Response::new(Vec::new()));
    };
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(path);
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
            return Err(format!("{} is not a PNG, JPEG, WebP or GIF image", path.display()));
        }
        let size = std::fs::metadata(&path).map_err(message)?.len();
        if size > MAX_BACKGROUND {
            return Err(format!("{} is larger than 24 MiB", path.display()));
        }
        let bytes = std::fs::read(&path).map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

/// Copy the newest log of an instance to `path`.
#[tauri::command]
fn export_log(state: State<'_, AppState>, name: String, path: String) -> Result<(), String> {
    let launcher = state_launcher(&state);
    let dir = launcher.instance_dir(&name).map_err(message)?;
    let log = tntl_app::newest_log(&dir).ok_or_else(|| format!("{name} has no log yet"))?;
    std::fs::copy(&log, &path).map_err(message)?;
    Ok(())
}

/// Icon bytes; empty when the instance has no custom icon.
#[tauri::command]
async fn instance_icon(state: State<'_, AppState>, name: String) -> Result<tauri::ipc::Response, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = launcher.instance_icon(&name).map_err(message)?.unwrap_or_default();
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn export_archive(
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<tntl_instance::archive::ArchiveReport, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .export_archive(&name, std::path::Path::new(&path))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn import_archive(state: State<'_, AppState>, path: String, name: String) -> Result<Instance, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .import_archive(std::path::Path::new(&path), &name)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn list_crash_reports(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<tntl_instance::crashes::CrashReport>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.crash_reports(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn read_crash_report(state: State<'_, AppState>, name: String, file: String) -> Result<String, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.read_crash_report(&name, &file).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn delete_crash_report(state: State<'_, AppState>, name: String, file: String) -> Result<(), String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.delete_crash_report(&name, &file).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn delete_crash_reports(
    state: State<'_, AppState>,
    name: String,
    files: Vec<String>,
) -> Result<Vec<tntl_instance::crashes::CrashReport>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.delete_crash_reports(&name, &files).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn list_screenshots(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<tntl_instance::screenshots::Screenshot>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.screenshots(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn read_screenshot(
    state: State<'_, AppState>,
    name: String,
    file: String,
) -> Result<tauri::ipc::Response, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = launcher.read_screenshot(&name, &file).map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn read_screenshot_thumbnail(
    state: State<'_, AppState>,
    name: String,
    file: String,
    width: Option<u32>,
) -> Result<tauri::ipc::Response, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let width = width.unwrap_or_else(tntl_instance::screenshots::default_thumbnail_width);
        let bytes = launcher
            .read_screenshot_thumbnail(&name, &file, width)
            .map_err(message)?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn delete_screenshot(state: State<'_, AppState>, name: String, file: String) -> Result<(), String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.delete_screenshot(&name, &file).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
fn list_servers(state: State<'_, AppState>, name: String) -> Result<Vec<tntl_instance::servers::ServerEntry>, String> {
    state_launcher(&state).servers(&name).map_err(message)
}

#[tauri::command]
fn save_servers(
    state: State<'_, AppState>,
    name: String,
    servers: Vec<tntl_instance::servers::ServerEntry>,
) -> Result<Vec<tntl_instance::servers::ServerEntry>, String> {
    ensure_stopped(&state, &name)?;
    state_launcher(&state).save_servers(&name, &servers).map_err(message)
}

#[tauri::command]
async fn disk_usage(state: State<'_, AppState>, name: String) -> Result<tntl_app::DiskUsage, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.disk_usage(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn cleanup_instance(state: State<'_, AppState>, name: String) -> Result<tntl_app::CleanupReport, String> {
    ensure_stopped(&state, &name)?;
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.cleanup(&name).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<tntl_app::AccountsResponse, String> {
    state_launcher(&state).accounts().map_err(message)
}

#[tauri::command]
fn add_offline_account(state: State<'_, AppState>, name: String) -> Result<tntl_app::AccountView, String> {
    state_launcher(&state).add_offline_account(&name).map_err(message)
}

#[tauri::command]
fn remove_account(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state_launcher(&state).remove_account(&id).map_err(message)
}

#[tauri::command]
fn rename_offline_account(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<tntl_app::AccountView, String> {
    state_launcher(&state)
        .rename_offline_account(&id, &name)
        .map_err(message)
}

#[tauri::command]
fn set_current_account(state: State<'_, AppState>, id: String) -> Result<tntl_app::AccountView, String> {
    state_launcher(&state).set_current_account(&id).map_err(message)
}

#[tauri::command]
fn update_account(
    state: State<'_, AppState>,
    id: String,
    skin_model: Option<String>,
    apply_skin: Option<bool>,
) -> Result<tntl_app::AccountView, String> {
    state_launcher(&state)
        .update_account(&id, skin_model.as_deref(), apply_skin)
        .map_err(message)
}

#[tauri::command]
async fn set_account_skin(
    state: State<'_, AppState>,
    id: String,
    path: String,
    model: Option<String>,
) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|error| format!("cannot read {path}: {error}"))?;
        launcher
            .set_account_skin(&id, &bytes, model.as_deref())
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn clear_account_skin(state: State<'_, AppState>, id: String) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.clear_account_skin(&id).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
fn account_skin(state: State<'_, AppState>, id: String) -> Result<tauri::ipc::Response, String> {
    let bytes = state_launcher(&state)
        .account_skin(&id)
        .map_err(message)?
        .unwrap_or_default();
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn account_cape(state: State<'_, AppState>, id: String) -> Result<tauri::ipc::Response, String> {
    let bytes = state_launcher(&state)
        .account_cape(&id)
        .map_err(message)?
        .unwrap_or_default();
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn default_skins(state: State<'_, AppState>) -> Vec<&'static str> {
    state_launcher(&state).default_skins()
}

#[tauri::command]
fn default_skin_image(state: State<'_, AppState>, key: String) -> Result<tauri::ipc::Response, String> {
    let bytes = state_launcher(&state).default_skin_image(&key).map_err(message)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn set_default_skin(
    state: State<'_, AppState>,
    id: String,
    key: String,
) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.set_default_skin(&id, &key).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn preview_online_skin(
    state: State<'_, AppState>,
    nickname: String,
    source: Option<String>,
) -> Result<tntl_app::OnlineSkinPreview, String> {
    let launcher = state_launcher(&state);
    let source = source.unwrap_or_else(|| "auto".to_string());
    tauri::async_runtime::spawn_blocking(move || launcher.preview_online_skin(&nickname, &source).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn apply_online_skin(
    state: State<'_, AppState>,
    id: String,
    nickname: String,
    source: Option<String>,
) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    let source = source.unwrap_or_else(|| "auto".to_string());
    tauri::async_runtime::spawn_blocking(move || launcher.apply_online_skin(&id, &nickname, &source).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn apply_gallery_skin(
    state: State<'_, AppState>,
    id: String,
    skin: Vec<u8>,
    slim: bool,
) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.apply_gallery_skin(&id, &skin, slim).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn skin_gallery(
    state: State<'_, AppState>,
    filter: Option<String>,
    after: Option<String>,
    count: Option<usize>,
) -> Result<tntl_app::GalleryPage, String> {
    let launcher = state_launcher(&state);
    let category = filter.unwrap_or_else(|| "latest".to_string());
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .skin_gallery(&category, after.as_deref(), count.unwrap_or(16))
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn set_account_cape(
    state: State<'_, AppState>,
    id: String,
    cape: Option<String>,
) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.set_account_cape(&id, cape.as_deref()).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn refresh_account(state: State<'_, AppState>, id: String) -> Result<tntl_app::AccountView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.refresh_account(&id).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn start_msa_login(state: State<'_, AppState>) -> Result<tntl_app::DeviceCode, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.start_msa_login().map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn poll_msa_login(state: State<'_, AppState>, device_code: String) -> Result<tntl_app::MsaPoll, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.poll_msa_login(&device_code).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn search_modpacks(
    state: State<'_, AppState>,
    query: String,
    sort: String,
    limit: u32,
    offset: u32,
) -> Result<tntl_app::PackPage, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher.search_modpacks(&query, &sort, limit, offset).map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn install_modpack_project(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project: String,
    instance_name: Option<String>,
) -> Result<tntl_app::ModpackReport, String> {
    let launcher = state_launcher(&state);
    let job = "modpack".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = tntl_source::cancel::begin();
        launcher
            .install_modpack_project(
                &project,
                instance_name.as_deref(),
                &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                },
                &|event| {
                    emit_tagged(&app, "pack-progress", &job, &event);
                },
            )
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn search_curseforge_packs(
    state: State<'_, AppState>,
    query: String,
    sort: String,
    limit: u32,
    offset: u32,
) -> Result<tntl_app::CursePackPage, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .search_curseforge_packs(&query, &sort, limit, offset)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn install_curseforge_pack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: u64,
    file_id: Option<u64>,
    instance_name: Option<String>,
) -> Result<tntl_app::ModpackReport, String> {
    let launcher = state_launcher(&state);
    let job = "modpack".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = tntl_source::cancel::begin();
        launcher
            .install_curseforge_pack(
                project_id,
                file_id,
                instance_name.as_deref(),
                &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                },
                &|event| {
                    emit_tagged(&app, "pack-progress", &job, &event);
                },
            )
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn search_ftb_packs(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> Result<Vec<tntl_app::FtbPackView>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.search_ftb_packs(&query, limit).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn ftb_pack(state: State<'_, AppState>, id: u64) -> Result<tntl_app::FtbPackView, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || launcher.ftb_pack(id).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
async fn install_ftb_pack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    pack_id: u64,
    version_id: Option<u64>,
    instance_name: Option<String>,
) -> Result<tntl_app::ModpackReport, String> {
    let launcher = state_launcher(&state);
    let job = "modpack".to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = tntl_source::cancel::begin();
        launcher
            .install_ftb_pack(
                pack_id,
                version_id,
                instance_name.as_deref(),
                &|event| {
                    emit_tagged(&app, "install-progress", &job, &event);
                },
                &|event| {
                    emit_tagged(&app, "pack-progress", &job, &event);
                },
            )
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
async fn server_status(host: String, port: u16) -> Result<tntl_status::ServerStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        tntl_status::ping(&host, port, std::time::Duration::from_millis(4000)).map_err(message)
    })
    .await
    .map_err(message)?
}

/// Native save dialog. Returns the chosen path.
#[tauri::command]
async fn pick_save_file(title: String, file_name: String, extensions: Vec<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title(title).set_file_name(file_name);
        if !extensions.is_empty() {
            let filters: Vec<&str> = extensions.iter().map(String::as_str).collect();
            dialog = dialog.add_filter("Supported files", &filters);
        }
        dialog.save_file().map(|path| path.display().to_string())
    })
    .await
    .ok()
    .flatten()
}

/// Native file picker. `extensions` are bare suffixes such as `jar` or `zip`.
#[tauri::command]
async fn pick_file(title: String, extensions: Vec<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if !extensions.is_empty() {
            let filters: Vec<&str> = extensions.iter().map(String::as_str).collect();
            dialog = dialog.add_filter("Supported files", &filters);
        }
        dialog.pick_file().map(|path| path.display().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
async fn pick_folder(title: String, start: Option<String>) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        // Opening at the folder the user last used beats making them walk down
        // from `$HOME` every time. A path that no longer exists is ignored
        // rather than shown as an error.
        if let Some(start) = start.filter(|path| !path.trim().is_empty()) {
            let start = PathBuf::from(start);
            let dir = if start.is_dir() {
                Some(start)
            } else {
                start.parent().filter(|parent| parent.is_dir()).map(Path::to_path_buf)
            };
            if let Some(dir) = dir {
                dialog = dialog.set_directory(dir);
            }
        }
        dialog
            .pick_folder()
            .map(|path| path.display().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
fn is_directory(path: String) -> bool {
    PathBuf::from(path).is_dir()
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    // Every caller asks for a folder. Opening a file also asks the OS to run
    // its handler, so a crafted path could launch an executable from IPC.
    if !path.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("explorer");
        command.arg(&path);
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&path);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot open {}: {error}", path.display()))
}

#[tauri::command]
fn open_instance_folder(state: State<'_, AppState>, name: String, relative: Option<String>) -> Result<(), String> {
    let launcher = state_launcher(&state);
    let mut target = launcher.instance_location(&name).map_err(message)?.game_dir;
    if let Some(relative) = relative.filter(|value| !value.trim().is_empty()) {
        let relative = Path::new(relative.trim());
        let safe = !relative.is_absolute()
            && relative
                .components()
                .all(|component| matches!(component, std::path::Component::Normal(_)));
        if !safe {
            return Err(format!("{relative:?} is not a subfolder of the instance"));
        }
        target.push(relative);
    }
    // `minecraft`, `screenshots` and `saves/<world>` only appear once the game
    // or a command writes them, so "open the instance folder" right after
    // creating an instance used to fail on a folder that was simply never
    // created. The target here is always a folder, so make it.
    if !target.exists() {
        std::fs::create_dir_all(&target)
            .map_err(|error| format!("cannot create {}: {error}", target.display()))?;
    }
    open_path(target.display().to_string())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let url = url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("only http(s) links can be opened".to_string());
    }
    #[cfg(target_os = "windows")]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("cmd");
        // `cmd /C start` re-parses its arguments; a bare URL containing `&`
        // would split the command line and run the tail. Quote it as a single
        // raw argument.
        command
            .arg("/C")
            .arg("start")
            .arg("")
            .raw_arg(format!("\"{}\"", url.replace('"', "%22")));
        command.creation_flags(0x0800_0000);
        command
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot open {url}: {error}"))
}

fn message(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

/// The frontend calls this once its views are mounted: the last startup stage
/// in `launcher.log`. A window that opens but never logs this stays blank.
#[tauri::command]
fn frontend_ready(state: State<'_, AppState>) {
    state.frontend_ready.store(true, std::sync::atomic::Ordering::Relaxed);
    append_log("frontend", "the interface finished mounting");
}

/// Integer major version shown in the About card; `--version` prints the same.
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION_MAJOR")
}

/// Milliseconds: two launches within the same second used to share a log file.
fn timestamp() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// WebKitGTK renders through GBM buffers by default. On the NVIDIA proprietary
/// driver that allocation fails ("Failed to create GBM buffer of size ..."),
/// which leaves the whole webview blank, so fall back to the shared memory path.
/// An explicit environment value always wins.
#[cfg(target_os = "linux")]
fn configure_webview() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

/// Data directory passed on the command line or through `TNTL_ROOT`. Only an
/// absolute directory counts: a dropped file or an OS flag must not become the
/// data directory.
fn env_root() -> Option<PathBuf> {
    std::env::var_os("TNTL_ROOT")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::args()
                .nth(1)
                .filter(|arg| !arg.starts_with('-'))
                .map(PathBuf::from)
        })
        .filter(|path| path.is_absolute())
        .map(|path| tntl_store::simplify_path(&path))
        .filter(|path| !is_network_path(path))
}

/// Network shares are refused for the data directory: the account file holds
/// refresh tokens and every write would travel over SMB.
fn is_network_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with("\\\\") || text.starts_with("//")
}

fn initial_root() -> PathBuf {
    if let Some(path) = env_root() {
        // `TNTL_ROOT` may name a directory that does not exist yet (the docs
        // use `~/tntl`). Create it, then validate *without* writing a marker:
        // a populated unrelated directory or another launcher's game root must
        // fall through to the first-run guide, not be claimed at startup.
        if !path.exists() {
            let _ = std::fs::create_dir_all(&path);
        }
        if Launcher::from_root(Some(path.clone())).check_root().is_ok() {
            return path;
        }
    }
    if let Some(root) = store::configured_root() {
        return root;
    }
    store::unconfigured_root()
}

/// A GUI-subsystem binary dies without a word when startup fails or a thread
/// panics, which is impossible to report from the user's side. Append to a log
/// file and show the reason in a dialog instead. Startup stages go here too, so
/// a run that dies before the window opens shows how far it got.
fn append_log(kind: &str, detail: &str) -> Option<PathBuf> {
    let path = store::bootstrap_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("logs")
        .join("launcher.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Every start appends, so keep the file from growing forever.
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 256 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    let entry = format!("[{}] {kind}\n{detail}\n\n", timestamp());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = file.write_all(entry.as_bytes());
    }
    Some(path)
}

/// Details the launcher cannot ask the user for. A start that dies before the
/// window opens is almost always a missing WebView2 runtime or a data folder
/// the current account cannot write, so record both.
fn startup_notes(root: &Path) -> String {
    let mut notes = vec![format!(
        "version {} on {} {}",
        env!("CARGO_PKG_VERSION_MAJOR"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )];
    notes.push(format!("launcher root {} writable={}", root.display(), writable(root)));
    match dirs::data_local_dir() {
        Some(local) => {
            let webview = local.join("io.github.busybin.tntl");
            notes.push(format!(
                "webview data {}: exists={} writable={}",
                webview.display(),
                webview.is_dir(),
                writable(&webview)
            ));
            notes.push(webview_runtime(&local));
        }
        None => notes.push("no local app data directory".to_string()),
    }
    if let Some(data) = dirs::data_dir() {
        let launcher = data.join("tntl");
        notes.push(format!(
            "launcher data {} writable={}",
            launcher.display(),
            writable(&launcher)
        ));
    }
    notes.push(format!("elevated={}", elevated()));
    notes.join("\n")
}

fn writable(dir: &Path) -> bool {
    // A diagnostic must not create the data directory before the first-run
    // guide; checking the existing path is enough.
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join("startup-probe");
    let written = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(probe);
    written
}

/// Whether the token carries the high mandatory level, i.e. whether this is the
/// "run as administrator" launch the user compared against.
fn elevated() -> bool {
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("whoami")
            .arg("/groups")
            .creation_flags(0x0800_0000)
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).contains("S-1-16-12288"))
            .unwrap_or(false)
    }
}

fn webview_runtime(local: &Path) -> String {
    let roots = [
        PathBuf::from(r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application"),
        local.join(r"Microsoft\EdgeWebView\Application"),
    ];
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        // The runtime keeps its builds in version folders next to `SetupMetrics`.
        let mut versions: Vec<String> = entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with(|first: char| first.is_ascii_digit()))
            .collect();
        versions.sort_by_key(|name| {
            let mut parts = [0u64; 4];
            for (slot, part) in parts.iter_mut().zip(name.split('.')) {
                *slot = part.parse().unwrap_or(0);
            }
            parts
        });
        if let Some(latest) = versions.last() {
            return format!("webview2 runtime {latest} at {}", root.display());
        }
    }
    "webview2 runtime not found".to_string()
}

fn report_failure(title: &str, detail: &str) {
    let path = append_log(title, detail);
    let where_to = path
        .map(|path| format!("\n\nA log was written to {}", path.display()))
        .unwrap_or_default();
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(format!("TNTL {}", env!("CARGO_PKG_VERSION_MAJOR")))
        .set_description(format!("{title}\n\n{detail}{where_to}"))
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let detail = format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture());
        report_failure("TNTL stopped unexpectedly", &detail);
    }));
}

#[tauri::command]
async fn update_check(state: State<'_, AppState>) -> Result<tntl_app::update::UpdateStatus, String> {
    // Building a Launcher applies the proxy the user configured.
    let _ = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(|| tntl_app::update::check_with(install_kind()))
        .await
        .map_err(|error| error.to_string())?
        .map_err(message)
}

/// How this copy was installed; decides which release asset can replace it.
fn install_kind() -> tntl_app::update::InstallKind {
    #[cfg(windows)]
    {
        let system = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .map(|dir| {
                let text = dir.to_string_lossy().to_ascii_lowercase();
                text.contains("program files") || text.contains("programdata")
            })
            .unwrap_or(false);
        return if system {
            tntl_app::update::InstallKind::Setup
        } else {
            tntl_app::update::InstallKind::Portable
        };
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("APPIMAGE").is_some() {
            return tntl_app::update::InstallKind::AppImage;
        }
        let system = std::env::current_exe()
            .ok()
            .map(|exe| {
                let text = exe.to_string_lossy();
                ["/usr/", "/opt/", "/snap/", "/app/"]
                    .iter()
                    .any(|prefix| text.starts_with(prefix))
            })
            .unwrap_or(false);
        return if system {
            tntl_app::update::InstallKind::Package
        } else {
            tntl_app::update::InstallKind::Portable
        };
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        tntl_app::update::InstallKind::Auto
    }
}

#[tauri::command]
async fn update_download(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    asset: tntl_app::update::UpdateAsset,
) -> Result<String, String> {
    let _ = state_launcher(&state);
    let dir = store::bootstrap_dir()
        .ok_or_else(|| "no config directory available".to_string())?
        .join("updates");
    tauri::async_runtime::spawn_blocking(move || {
        let mut sent = 0u64;
        let handle = app.clone();
        let path = tntl_app::update::download(&asset, &dir, &mut |done| {
            if done >= sent + 512 * 1024 {
                sent = done;
                let _ = handle.emit("update-progress", serde_json::json!({ "done": done }));
            }
        })
        .map_err(message)?;
        Ok(path.display().to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Swap the executable (or start the installer) and exit; on Linux deb the file
/// is only returned so the user can install it themselves.
#[tauri::command]
fn update_apply(app: tauri::AppHandle, state: State<'_, AppState>, path: String) -> Result<String, String> {
    if state.game.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
        return Err("close the running game before installing an update".to_string());
    }
    // Only files this launcher downloaded may be installed, whatever the
    // webview asks for.
    let file = PathBuf::from(&path);
    let updates = store::bootstrap_dir()
        .ok_or_else(|| "no config directory available".to_string())?
        .join("updates");
    let inside = file
        .parent()
        .and_then(|parent| parent.canonicalize().ok())
        .zip(updates.canonicalize().ok())
        .is_some_and(|(parent, updates)| parent == updates);
    if !inside {
        return Err(format!("{} is not a downloaded update", file.display()));
    }
    update_apply::apply(&app, &file)
}

#[tauri::command]
fn unregister_version(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state_launcher(&state).unregister_version(&id).map_err(message)
}

#[tauri::command]
fn restore_version(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state_launcher(&state).restore_version(&id).map_err(message)
}

#[tauri::command]
fn restore_instance(state: State<'_, AppState>, name: String, dir: Option<String>) -> Result<(), String> {
    // `dir` names the exact folder when two instances share a name.
    let dir = dir.map(PathBuf::from);
    state_launcher(&state)
        .restore_instance_at(&name, dir.as_deref())
        .map_err(message)
}

/// Stop listing a removed entry for good. Files are left where they are.
#[tauri::command]
fn dismiss_instance(state: State<'_, AppState>, name: String, dir: Option<String>) -> Result<(), String> {
    let dir = dir.map(PathBuf::from);
    state_launcher(&state)
        .dismiss_instance_at(&name, dir.as_deref())
        .map_err(message)
}

/// Instance folders the library cannot read, so the user can open or drop them.
#[tauri::command]
async fn broken_instances(state: State<'_, AppState>) -> Result<Vec<tntl_app::BrokenInstance>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || Ok(launcher.broken_instances()))
        .await
        .map_err(message)?
}

/// Removed entries whose files are still on disk.
#[tauri::command]
async fn removed_instances(state: State<'_, AppState>) -> Result<Vec<tntl_app::RemovedInstance>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || Ok(launcher.removed_instances()))
        .await
        .map_err(message)?
}

/// Forget a folder even when its `instance.json` is broken or missing.
#[tauri::command]
async fn forget_instance_dir(state: State<'_, AppState>, name: String, dir: Option<String>) -> Result<String, String> {
    let launcher = state_launcher(&state);
    let dir = dir.map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        launcher
            .forget_instance_dir_at(&name, dir.as_deref())
            .map(|dir| dir.display().to_string())
            .map_err(message)
    })
    .await
    .map_err(message)?
}

/// Versions hidden from the list but still installed.
#[tauri::command]
async fn hidden_versions(state: State<'_, AppState>) -> Result<Vec<tntl_app::InstalledVersion>, String> {
    let launcher = state_launcher(&state);
    tauri::async_runtime::spawn_blocking(move || Ok(launcher.hidden_version_details()))
        .await
        .map_err(message)?
}

fn main() {
    // Answer `--version` before the toolkit starts: the packaged shell has no
    // CLI binary, so this is how a terminal finds out what is installed.
    if std::env::args().skip(1).any(|arg| arg == "--version" || arg == "-V") {
        // A GUI-subsystem process may have no usable stdout handle (double
        // click, or a terminal that did not pass one on); writing to it must
        // not panic before the error hook exists.
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), "tntl {}", env!("CARGO_PKG_VERSION_MAJOR"));
        return;
    }

    install_panic_hook();
    let root = initial_root();
    append_log("start", &startup_notes(&root));
    // `TNTL_ROOT` pointing at a refused directory used to leave `configured`
    // true while the app ran from `unconfigured/`: installs landed in a folder
    // the user never chose. Only the root actually in use may count.
    let env_root = env_root().filter(|path| path == &root);
    let configured = store::configured_root().is_some() || env_root.is_some();
    if configured {
        // Recover interrupted file transactions and a half-finished bisect
        // exactly once, before any command builds its own Launcher.
        Launcher::from_root(Some(root.clone())).recover_transactions();
    }
    if let Some(path) = &env_root {
        let _ = store::remember_root(path);
        let mut bootstrap = store::load_bootstrap();
        bootstrap.schema = 2;
        bootstrap.root = Some(path.display().to_string());
        bootstrap.onboarded = true;
        let _ = store::save_bootstrap(&bootstrap);
    }
    // Backups pile up next to every file we had to overwrite. Drop the old
    // ones in the background; only files this project named `*.bak*` are
    // candidates, and the newest few of each file stay.
    if configured {
        let root = root.clone();
        std::thread::spawn(move || {
            let detail = match tntl_store::purge_backups(&root, 3, std::time::Duration::from_secs(30 * 24 * 3600)) {
                Ok(report) if report.files > 0 => Some(format!(
                    "removed {} old backup file(s), {} bytes",
                    report.files, report.bytes
                )),
                Ok(_) => None,
                Err(error) => Some(format!("cannot clean old backups: {error}")),
            };
            if let Some(detail) = detail {
                let _ = append_log("backups", &detail);
            }
        });
    }

    #[cfg(target_os = "linux")]
    configure_webview();

    let started = tauri::Builder::default()
        .setup(|app| {
            // The window and the webview exist at this point. A log that stops
            // at "window" means the frontend never became interactive.
            append_log("window", "the main window was created");
            // 1120x720 is in logical pixels. On a 1366x768 display at 150% the
            // work area is about 910x475, so the configured minimum (900x600)
            // would put the bottom of the window off screen with no way to
            // reach it. Shrink to this monitor and lower the minimum for the
            // session; a large screen keeps the default size.
            if let Some(window) = app.get_webview_window("main") {
                if let Ok(Some(monitor)) = window.current_monitor() {
                    let screen = monitor.size().to_logical::<f64>(monitor.scale_factor());
                    let width = (screen.width - 40.0).clamp(640.0, 1120.0);
                    let height = (screen.height - 80.0).clamp(400.0, 720.0);
                    let _ = window.set_min_size(Some(tauri::LogicalSize::new(width.min(900.0), height.min(600.0))));
                    let _ = window.set_size(tauri::LogicalSize::new(width, height));
                    let _ = window.center();
                }
            }
            // A missing/broken WebView2 runtime on Windows leaves an empty
            // window with no error: the process is alive, the frontend never
            // mounts, and the user has nothing to act on. Give it 20 seconds,
            // then say what to install.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(20));
                let ready = handle
                    .try_state::<AppState>()
                    .is_some_and(|state| state.frontend_ready.load(std::sync::atomic::Ordering::Relaxed));
                if ready {
                    return;
                }
                append_log(
                    "frontend",
                    "no interface after 20 s; WebView runtime missing or the frontend failed to load",
                );
                #[cfg(windows)]
                let _ = rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Error)
                    .set_title("TNTL")
                    .set_description(
                        "The launcher window stayed empty.\n\nInstall or repair the Microsoft Edge WebView2 Runtime, then start TNTL again. The launcher log has the details.",
                    )
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
            });
            Ok(())
        })
        .manage(AppState {
            root: Mutex::new(root),
            configured: std::sync::atomic::AtomicBool::new(configured),
            game: Mutex::new(None),
            launching: std::sync::atomic::AtomicBool::new(false),
            frontend_ready: std::sync::atomic::AtomicBool::new(false),
            bisect_running: Arc::new(AtomicBool::new(false)),
            bisect_cancel: Arc::new(AtomicBool::new(false)),
        })
        .invoke_handler(tauri::generate_handler![
            roots,
            set_root,
            forget_root,
            session,
            path_info,
            choose_data_root,
            migrate_legacy,
            import_added_path,
            unregister_version,
            restore_version,
            restore_instance,
            dismiss_instance,
            broken_instances,
            removed_instances,
            forget_instance_dir,
            hidden_versions,
            update_check,
            update_download,
            update_apply,
            bootstrap,
            list_instances,
            list_sources,
            add_source,
            remove_source,
            list_versions,
            list_loaders,
            loader_status,
            install_loader,
            remove_loader,
            check_loader_update,
            install_version,
            modpack_info,
            archive_kind,
            install_modpack,
            java_offers,
            install_java,
            create_instance,
            save_instance,
            clear_instance_java,
            load_instance,
            delete_instance,
            installed_versions,
            delete_version,
            create_instance_from_version,
            rename_instance,
            import_candidates,
            import_instance,
            list_mods,
            mod_categories,
            diagnose_instance,
            analyze_log,
            set_mod_enabled,
            mod_problem_ignores,
            set_mod_problem_ignored,
            remove_mod,
            search_mods,
            install_mods,
            install_missing_deps,
            fix_dependency_versions,
            search_projects,
            modrinth_categories,
            has_curseforge_key,
            curseforge_categories,
            mod_game_versions,
            install_projects,
            project_versions,
            install_project_version,
            list_content,
            set_content_enabled,
            move_resource_pack,
            remove_content,
            content_icon,
            mod_icon,
            world_icon,
            remote_image,
            check_updates,
            check_dependency_updates,
            memory_advice,
            update_content,
            check_pack_update,
            update_pack,
            repair_instance,
            cancel_download,
            list_worlds,
            duplicate_world,
            list_datapacks,
            set_datapack_enabled,
            add_datapack,
            delete_datapack,
            background_image,
            export_log,
            list_world_backups,
            backup_world,
            delete_world_backup,
            delete_world,
            trash_entries,
            restore_trash,
            delete_trash,
            empty_trash,
            import_world,
            add_local_mod,
            add_local_content,
            duplicate_instance,
            export_instance,
            launcher_settings,
            save_launcher_settings,
            set_instance_icon,
            clear_instance_icon,
            instance_icon,
            export_archive,
            import_archive,
            list_crash_reports,
            read_crash_report,
            delete_crash_report,
            delete_crash_reports,
            set_mods_enabled,
            bisect_plan,
            start_bisect,
            stop_bisect,
            list_screenshots,
            read_screenshot,
            read_screenshot_thumbnail,
            delete_screenshot,
            list_servers,
            save_servers,
            disk_usage,
            cleanup_instance,
            set_instance_memory,
            pick_file,
            pick_folder,
            is_directory,
            pick_save_file,
            open_path,
            open_instance_folder,
            open_url,
            frontend_ready,
            app_version,
            launch_instance,
            stop_game,
            running_instance,
            read_instance_log,
            list_accounts,
            add_offline_account,
            remove_account,
            rename_offline_account,
            set_current_account,
            update_account,
            set_account_skin,
            clear_account_skin,
            account_skin,
            account_cape,
            set_default_skin,
            preview_online_skin,
            apply_online_skin,
            apply_gallery_skin,
            skin_gallery,
            default_skins,
            default_skin_image,
            set_account_cape,
            refresh_account,
            start_msa_login,
            poll_msa_login,
            search_modpacks,
            install_modpack_project,
            search_curseforge_packs,
            install_curseforge_pack,
            search_ftb_packs,
            ftb_pack,
            install_ftb_pack,
            server_status
        ])
        .run(tauri::generate_context!());
    if let Err(error) = started {
        report_failure("TNTL could not start", &format!("{error:#}"));
        std::process::exit(1);
    }
    append_log("exit", "the event loop ended");
}
