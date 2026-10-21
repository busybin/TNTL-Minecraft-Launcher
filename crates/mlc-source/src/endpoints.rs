//! The only place that knows network hosts.

pub const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const LEGACY_VERSION_MANIFEST: &str = "https://launchermeta.mojang.com/mc/game/version_manifest.json";
pub const LIBRARIES: &str = "https://libraries.minecraft.net/";
pub const RESOURCES: &str = "https://resources.download.minecraft.net/";
pub const LAUNCHER_NAME: &str = "mc-launcher";

pub fn user_agent() -> String {
    format!("{LAUNCHER_NAME}/{}", env!("CARGO_PKG_VERSION"))
}
