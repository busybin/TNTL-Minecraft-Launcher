//! Hosts shared by several crates; crate-specific API hosts live next to the
//! crate that calls them.

pub const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const LEGACY_VERSION_MANIFEST: &str = "https://launchermeta.mojang.com/mc/game/version_manifest.json";
pub const LIBRARIES: &str = "https://libraries.minecraft.net/";
pub const RESOURCES: &str = "https://resources.download.minecraft.net/";

/// Fabric and Quilt loader metadata (official project services).
pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub const QUILT_META: &str = "https://meta.quiltmc.org/v3";
/// Legacy Fabric keeps 1.8–1.13.2 on its own metadata and maven.
pub const LEGACY_FABRIC_META: &str = "https://meta.legacyfabric.net/v2";
/// Fallback maven repositories advertised by the loader profiles.
pub const FABRIC_MAVEN: &str = "https://maven.fabricmc.net/";
pub const QUILT_MAVEN: &str = "https://maven.quiltmc.org/repository/release/";
pub const LEGACY_FABRIC_MAVEN: &str = "https://maven.legacyfabric.net/";
/// Modrinth v2 API: project search, versions and files.
pub const MODRINTH_API: &str = "https://api.modrinth.com/v2";
/// CurseForge API: search, files and fingerprints. Needs the user's own key.
pub const CURSEFORGE_API: &str = "https://api.curseforge.com/v1";
/// FTB modpacks: the same public API the FTB App and Prism use.
pub const FTB_API: &str = "https://api.modpacks.ch/public";
/// Mojang's Java runtimes, the same ones the official launcher uses.
pub const JAVA_RUNTIMES: &str =
    "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
/// Eclipse Adoptium (Temurin) API: JDKs for versions Mojang does not ship.
pub const ADOPTIUM_API: &str = "https://api.adoptium.net/v3";
pub const LAUNCHER_NAME: &str = "tntl";

/// Hosts the launcher may contact, from the tables in `docs/02-endpoints.md`.
/// The browser-only links in that document are listed as well; the client
/// never requests them itself.
const ALLOWED_HOSTS: &[&str] = &[
    "piston-meta.mojang.com",
    "launchermeta.mojang.com",
    "piston-data.mojang.com",
    "launcher.mojang.com",
    "libraries.minecraft.net",
    "resources.download.minecraft.net",
    "api.minecraftservices.com",
    "login.microsoftonline.com",
    "login.live.com",
    "user.auth.xboxlive.com",
    "xsts.auth.xboxlive.com",
    "meta.fabricmc.net",
    "maven.fabricmc.net",
    "meta.legacyfabric.net",
    "maven.legacyfabric.net",
    "meta.quiltmc.org",
    "maven.quiltmc.org",
    "maven.minecraftforge.net",
    "files.minecraftforge.net",
    "maven.neoforged.net",
    "repo.spongepowered.org",
    "repo1.maven.org",
    "api.modrinth.com",
    "cdn.modrinth.com",
    "api.modpacks.ch",
    "dist.modpacks.ch",
    "edge.forgecdn.net",
    "api.curseforge.com",
    "mediafilez.forgecdn.net",
    "api.adoptium.net",
    "api.mojang.com",
    "sessionserver.mojang.com",
    "skinsystem.ely.by",
    "textures.ely.by",
    "textures.minecraft.net",
    "api.mineskin.org",
    "cdn.mineskin.org",
    "textures.mineskin.org",
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "learn.microsoft.com",
    "console.curseforge.com",
    "www.curseforge.com",
    "modrinth.com",
];

/// Exact, case-insensitive match against the documented host table. A trailing
/// dot is accepted because it is the same DNS name.
pub fn allowed_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    ALLOWED_HOSTS.contains(&host.as_str())
}

/// Whether the launcher may request `url`.
///
/// HTTPS only, an allowlisted domain host, no credentials in the URL, no IP
/// literal, no port other than the HTTPS default, and no `..` in the raw path.
/// The last check reads the raw text because the URL parser removes dot
/// segments before the parsed path is available.
pub fn safe_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.has_authority() {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host.is_empty() || host.parse::<std::net::IpAddr>().is_ok() || !allowed_host(host) {
        return false;
    }
    if parsed.port().is_some_and(|port| port != 443) {
        return false;
    }
    let Some(after_scheme) = url.split_once("://").map(|(_, rest)| rest) else {
        return false;
    };
    let raw_path = after_scheme
        .find(['/', '?', '#'])
        .map(|index| &after_scheme[index..])
        .unwrap_or_default();
    let raw_path = raw_path.split(['?', '#']).next().unwrap_or_default();
    let decoded = raw_path.replace("%2e", ".").replace("%2E", ".");
    !decoded.split('/').any(|part| part == "..")
}

pub fn user_agent() -> String {
    format!("{LAUNCHER_NAME}/{}", env!("CARGO_PKG_VERSION_MAJOR"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_matches_documented_hosts_exactly() {
        for host in [
            "piston-meta.mojang.com",
            "libraries.minecraft.net",
            "resources.download.minecraft.net",
            "api.minecraftservices.com",
            "login.microsoftonline.com",
            "xsts.auth.xboxlive.com",
            "maven.neoforged.net",
            "cdn.modrinth.com",
            "mediafilez.forgecdn.net",
            "edge.forgecdn.net",
            "dist.modpacks.ch",
            "api.adoptium.net",
            "skinsystem.ely.by",
            "api.mineskin.org",
        ] {
            assert!(allowed_host(host), "{host} must be allowed");
        }
        assert!(allowed_host("LIBRARIES.MINECRAFT.NET"));
        assert!(!allowed_host("evil.example"));
        assert!(!allowed_host("libraries.minecraft.net.evil.example"));
        assert!(!allowed_host("cdn.modrinth.com.evil.example"));
    }

    #[test]
    fn safe_url_rejects_everything_outside_the_policy() {
        assert!(safe_url(
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
        ));
        assert!(safe_url("https://libraries.minecraft.net:443/a.jar"));
        assert!(!safe_url("http://libraries.minecraft.net/a.jar"));
        assert!(!safe_url("https://evil.example/a.jar"));
        assert!(!safe_url("https://user:pass@libraries.minecraft.net/a.jar"));
        assert!(!safe_url("https://127.0.0.1:8443/a.jar"));
        assert!(!safe_url("https://[::1]/a.jar"));
        assert!(!safe_url("https://libraries.minecraft.net:8443/a.jar"));
        assert!(!safe_url("https://libraries.minecraft.net/a/../b.jar"));
        assert!(!safe_url("https://libraries.minecraft.net/a/%2e%2e/b.jar"));
    }
}
