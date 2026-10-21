use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mlc_instance::Instance;
use mlc_java::JavaInstall;
use mlc_model::{Environment, VersionJson};
use mlc_resolve::{InstanceOptions, LaunchPlan, ResolveInput, VerifyMode, plan as build_plan};
use mlc_store::RootLayout;

use mlc_source::endpoints;

pub struct Launcher {
    pub root: PathBuf,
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
        if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
            bail!("invalid instance name: {name}");
        }
        Ok(self.instances_dir().join(name))
    }

    pub fn load_instance(&self, name: &str) -> Result<Instance> {
        let dir = self.instance_dir(name)?;
        Instance::load(&dir).with_context(|| format!("cannot load instance {name} at {}", dir.display()))
    }

    pub fn create_instance(&self, instance: &Instance) -> Result<PathBuf> {
        let dir = self.instance_dir(&instance.name)?;
        if dir.join(mlc_instance::INSTANCE_FILE).exists() {
            bail!(
                "instance {} already exists; pick another name with --name",
                instance.name
            );
        }
        instance.save(&dir)?;
        Ok(dir)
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
        let installs = mlc_java::discover();
        match mlc_java::select(&installs, required) {
            Some(install) => (install.path.clone(), Some(install.clone())),
            None => (PathBuf::from(if cfg!(windows) { "java.exe" } else { "java" }), None),
        }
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
