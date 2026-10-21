use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use mlc_instance::Instance;
use mlc_launch::{CrashKind, LaunchOptions};
use mlc_model::VersionJson;
use mlc_resolve::{LaunchPlan, MissingKind, VerifyMode};
use mlc_source::{InstallEvent, LoaderKind, endpoints};

use mlc_app::{InstallRequest, Launcher, list_instances};

#[derive(Parser)]
#[command(name = "mlc", version, about = "Minecraft launcher core (Windows and Linux)")]
struct Cli {
    /// Launcher data directory.
    #[arg(long, global = true, env = "MLC_ROOT")]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List Java runtimes found on this machine.
    Java,
    /// List versions published by Mojang.
    Versions {
        #[arg(long)]
        snapshots: bool,
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Install a vanilla version, or a version with a mod loader on top.
    Install {
        version: String,
        /// Mod loader to install: `fabric` or `quilt`.
        #[arg(long, value_name = "LOADER")]
        loader: Option<String>,
        /// Loader build; defaults to the newest stable one.
        #[arg(long)]
        loader_version: Option<String>,
        /// Skip the asset objects (the game will miss sounds and languages).
        #[arg(long)]
        no_assets: bool,
        /// Do not create an instance after installing.
        #[arg(long)]
        no_instance: bool,
        /// Instance name (defaults to the version id, or `<version>-<loader>`).
        #[arg(long)]
        name: Option<String>,
    },
    /// List loader builds published for a game version.
    Loaders {
        version: String,
        #[arg(long, default_value = "fabric", value_name = "LOADER")]
        loader: String,
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
    /// Register an existing .minecraft directory as an instance.
    Import {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        version: Option<String>,
    },
    /// List instances.
    List,
    /// Print the launch plan of an instance.
    Plan {
        instance: String,
        #[arg(long)]
        json: bool,
    },
    /// Launch an instance.
    Launch {
        instance: String,
        #[arg(long)]
        dry_run: bool,
        /// Kill the game after this many seconds.
        #[arg(long)]
        timeout: Option<u64>,
        /// Mirror game output to the terminal.
        #[arg(long)]
        echo: bool,
        /// Use this Java executable.
        #[arg(long)]
        java: Option<PathBuf>,
    },
    /// Verify every file an instance needs.
    Verify { instance: String },
    /// Show environment and installation information.
    Doctor,
}

fn main() {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("error: {error:#}");
            std::process::exit(1);
        }
    }
}

fn run(cli: Cli) -> Result<i32> {
    let launcher = Launcher::from_root(cli.root);
    match cli.command {
        Command::Java => cmd_java(),
        Command::Versions { snapshots, limit } => cmd_versions(snapshots, limit),
        Command::Install {
            version,
            loader,
            loader_version,
            no_assets,
            no_instance,
            name,
        } => cmd_install(
            &launcher,
            &version,
            loader.as_deref(),
            loader_version,
            no_assets,
            no_instance,
            name,
        ),
        Command::Loaders { version, loader, limit } => cmd_loaders(&version, &loader, limit),
        Command::Import { path, name, version } => cmd_import(&launcher, &path, name, version),
        Command::List => cmd_list(&launcher),
        Command::Plan { instance, json } => cmd_plan(&launcher, &instance, json),
        Command::Launch {
            instance,
            dry_run,
            timeout,
            echo,
            java,
        } => cmd_launch(&launcher, &instance, dry_run, timeout, echo, java.as_deref()),
        Command::Verify { instance } => cmd_verify(&launcher, &instance),
        Command::Doctor => cmd_doctor(&launcher),
    }
}

fn cmd_java() -> Result<i32> {
    let installs = mlc_java::discover();
    if installs.is_empty() {
        println!("no Java runtime found");
        return Ok(0);
    }
    for install in installs {
        println!(
            "Java {}  {}  {}",
            install.major,
            install.version,
            install.path.display()
        );
        if let Some(vendor) = &install.vendor {
            println!("  vendor: {vendor}");
        }
    }
    Ok(0)
}

fn cmd_versions(snapshots: bool, limit: usize) -> Result<i32> {
    let http = mlc_source::Http::new()?;
    let manifest = http.version_manifest()?;
    println!("latest release: {}", manifest.latest.release);
    println!("latest snapshot: {}", manifest.latest.snapshot);
    let mut shown = 0;
    for version in &manifest.versions {
        if !snapshots && version.version_type != "release" {
            continue;
        }
        println!("{:<20} {}", version.id, version.version_type);
        shown += 1;
        if shown >= limit {
            break;
        }
    }
    Ok(0)
}

fn cmd_install(
    launcher: &Launcher,
    version: &str,
    loader: Option<&str>,
    loader_version: Option<String>,
    no_assets: bool,
    no_instance: bool,
    name: Option<String>,
) -> Result<i32> {
    let mut request = InstallRequest::new(version);
    request.assets = !no_assets;
    if let Some(loader) = loader {
        let kind = LoaderKind::from_key(loader)
            .with_context(|| format!("unknown loader {loader}; expected fabric or quilt"))?;
        request.loader = Some(kind);
        request.loader_version = loader_version;
    } else if loader_version.is_some() {
        bail!("--loader-version needs --loader");
    }
    let instance_name = if no_instance {
        None
    } else {
        Some(name.unwrap_or_else(|| request.instance_name()))
    };
    request.instance = instance_name.clone();

    let last_stage = std::sync::Mutex::new(String::new());
    let report = launcher.install(&request, &|event: InstallEvent| {
        let mut stage = last_stage.lock().unwrap_or_else(|poison| poison.into_inner());
        if *stage != event.stage {
            println!("{}: {} files", event.stage, event.total);
            *stage = event.stage.to_string();
        }
    })?;
    println!(
        "installed {}: {} downloaded, {} already valid, {:.1} MiB",
        report.version_id,
        report.downloaded,
        report.skipped,
        report.bytes as f64 / (1024.0 * 1024.0)
    );
    if let Some(instance_name) = instance_name {
        println!("instance {instance_name} created");
        println!("launch it with: mlc launch {instance_name}");
    }
    Ok(0)
}

fn cmd_loaders(version: &str, loader: &str, limit: usize) -> Result<i32> {
    let kind =
        LoaderKind::from_key(loader).with_context(|| format!("unknown loader {loader}; expected fabric or quilt"))?;
    let http = mlc_source::Http::new()?;
    let versions = http.loader_versions(kind, version)?;
    if versions.is_empty() {
        println!("no {kind} build is published for {version}");
        return Ok(0);
    }
    for entry in versions.iter().take(limit) {
        let tag = if entry.stable { "stable" } else { "beta" };
        println!("{:<20} {tag}", entry.version);
    }
    Ok(0)
}

fn cmd_import(launcher: &Launcher, path: &Path, name: Option<String>, version: Option<String>) -> Result<i32> {
    let versions_dir = path.join("versions");
    if !versions_dir.is_dir() {
        bail!("{} does not look like a .minecraft directory", path.display());
    }
    let mut found: Vec<(String, String)> = Vec::new();
    for entry in std::fs::read_dir(&versions_dir)?.flatten() {
        let json_path = entry
            .path()
            .join(format!("{}.json", entry.file_name().to_string_lossy()));
        let Ok(bytes) = std::fs::read(&json_path) else {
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
            if !found.iter().any(|(_, id)| id == &wanted) {
                bail!("version {wanted} not found in {}", versions_dir.display());
            }
            wanted
        }
        None => {
            found.sort();
            found.last().map(|(_, id)| id.clone()).unwrap()
        }
    };
    let instance_name = name.unwrap_or_else(|| sanitize_name(&version_id));
    let mut instance = Instance::new(&instance_name, &version_id);
    instance.root = Some(path.to_path_buf());
    instance.game_dir = Some(path.to_path_buf());
    let dir = launcher.create_instance(&instance)?;
    println!(
        "imported {} as instance {} ({})",
        version_id,
        instance_name,
        dir.display()
    );
    Ok(0)
}

fn cmd_list(launcher: &Launcher) -> Result<i32> {
    let instances = list_instances(launcher)?;
    if instances.is_empty() {
        println!("no instances in {}", launcher.instances_dir().display());
        return Ok(0);
    }
    for instance in instances {
        let root = instance
            .root
            .as_ref()
            .map(|root| root.display().to_string())
            .unwrap_or_else(|| "launcher root".to_string());
        println!("{:<24} {:<20} {}", instance.name, instance.version_id, root);
    }
    Ok(0)
}

fn cmd_plan(launcher: &Launcher, name: &str, json: bool) -> Result<i32> {
    let instance = launcher.load_instance(name)?;
    let plan = launcher.plan_instance(&instance, None, VerifyMode::Exists)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&plan)?);
        return Ok(0);
    }
    print_plan(&plan);
    Ok(0)
}

fn cmd_verify(launcher: &Launcher, name: &str) -> Result<i32> {
    let instance = launcher.load_instance(name)?;
    let plan = launcher.plan_instance(&instance, None, VerifyMode::Hash)?;
    if plan.missing.is_empty() {
        println!("all files are valid");
        return Ok(0);
    }
    println!("{} problem(s) found:", plan.missing.len());
    print_missing(&plan);
    println!("run `mlc install {}` to repair", instance.version_id);
    Ok(2)
}

fn cmd_launch(
    launcher: &Launcher,
    name: &str,
    dry_run: bool,
    timeout: Option<u64>,
    echo: bool,
    java: Option<&Path>,
) -> Result<i32> {
    let instance = launcher.load_instance(name)?;
    let plan = launcher.plan_instance(&instance, java, VerifyMode::Exists)?;
    if dry_run {
        print_plan(&plan);
        return Ok(0);
    }
    if !plan.missing.is_empty() {
        print_missing(&plan);
        if plan.missing.iter().any(|missing| missing.kind == MissingKind::Java) {
            bail!("no usable Java found; run `mlc java` to see what is installed");
        }
        bail!(
            "instance {name} is incomplete; run `mlc install {}`",
            instance.version_id
        );
    }
    let instance_dir = launcher.instance_dir(name)?;
    let log_path = instance_dir.join("logs").join(format!("{}.log", timestamp()));
    let mut options = LaunchOptions::new(&log_path);
    options.echo = echo;
    let process = mlc_launch::launch(&plan, &options)?;
    println!("launched {} (pid {})", instance.version_id, process.id());
    println!("log: {}", log_path.display());
    let outcome = process.wait_timeout(timeout.map(Duration::from_secs))?;
    println!(
        "game exited with {:?} after {:.1}s",
        outcome.exit_code,
        outcome.duration_ms as f64 / 1000.0
    );
    if let Some(crash) = outcome.crash {
        if crash.kind == CrashKind::Terminated {
            println!("game terminated");
            return Ok(0);
        }
        println!("crash: {:?}", crash.kind);
        println!("  {}", crash.summary);
        for hint in crash.hints {
            println!("  - {hint}");
        }
        if crash.kind == CrashKind::Unknown {
            println!("check the log: {}", outcome.log_path.display());
        }
        return Ok(1);
    }
    Ok(0)
}

fn cmd_doctor(launcher: &Launcher) -> Result<i32> {
    println!("mc-launcher {}", env!("CARGO_PKG_VERSION"));
    println!("platform: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!("data dir: {}", launcher.root.display());
    println!("instances: {}", list_instances(launcher)?.len());
    println!("java:");
    let installs = mlc_java::discover();
    if installs.is_empty() {
        println!("  none found");
    }
    for install in installs {
        println!("  {} ({} {})", install.path.display(), install.major, install.version);
    }
    println!("endpoints:");
    println!("  manifest {}", endpoints::VERSION_MANIFEST);
    println!("  libraries {}", endpoints::LIBRARIES);
    println!("  resources {}", endpoints::RESOURCES);
    println!("  fabric {}", endpoints::FABRIC_META);
    println!("  quilt {}", endpoints::QUILT_META);
    Ok(0)
}

fn print_plan(plan: &LaunchPlan) {
    println!("version: {}", plan.version_id);
    println!("java: {}", plan.java.display());
    println!("main class: {}", plan.main_class);
    println!("working dir: {}", plan.working_dir.display());
    println!("classpath ({}):", plan.classpath.len());
    for entry in &plan.classpath {
        println!("  {}", entry.display());
    }
    println!("jvm args ({}):", plan.jvm_args.len());
    for arg in &plan.jvm_args {
        println!("  {arg}");
    }
    println!("game args ({}):", plan.game_args.len());
    for arg in &plan.game_args {
        println!("  {arg}");
    }
    if !plan.natives.is_empty() {
        println!("natives ({}):", plan.natives.len());
        for native in &plan.natives {
            println!("  {}", native.path.display());
        }
    }
    if !plan.missing.is_empty() {
        println!("missing ({}):", plan.missing.len());
        print_missing(plan);
    }
    for warning in &plan.warnings {
        println!("warning [{}]: {}", warning.code, warning.message);
    }
}

fn print_missing(plan: &LaunchPlan) {
    for missing in &plan.missing {
        let url = missing.url.as_ref().map(|url| format!("  {url}")).unwrap_or_default();
        println!("  [{:?}] {}{}", missing.kind, missing.path.display(), url);
    }
}

fn sanitize_name(value: &str) -> String {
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

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}
