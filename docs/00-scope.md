# Scope

## Product

A Minecraft launcher for Windows and Linux that uses official upstream sources
only. Users install the game from Mojang, install loaders from their official
metadata/maven, and manage mods, resource packs, shader packs, worlds and
instances.

## In scope

- Vanilla install: version manifest, version JSON, client jar, libraries,
  assets, logging config, Java runtime selection.
- Loaders: Fabric, Quilt, NeoForge, Forge (modern versions first), Legacy
  Fabric later.
- Content: mods, resource packs, shader packs, datapacks, worlds.
- Repositories: Modrinth and CurseForge.
- Accounts: Microsoft (OAuth device code / loopback), offline accounts.
- Java: detect installed JVMs, match the version requirement, remember the
  per-instance choice.
- Instances: isolation, per-instance settings, export/import (MultiMC/Prism
  format where practical).
- Diagnostics: structured logs, crash classification, missing-file report.
- Updates: signed self-update from GitHub Releases.

## Out of scope

- macOS and any Apple platform.
- Third-party mirror networks and unofficial launcher hubs.
- Region detection of any kind.
- MCBBS modpacks.
- authlib-injector, an external service, Yggdrasil third-party auth.
- an external service / built-in LAN relay.
- Telemetry and crash uploads.
- OptiFine auto-install (manual install may be supported later).
- Legacy versions before 1.13 at launch; add them after the core is stable.
- Feature parity with any existing launcher.

## Supported platforms

| OS | Architecture | Status |
|---|---|---|
| Windows 10/11 | x86_64 | target |
| Linux (desktop) | x86_64 | target |
| Windows | aarch64 | later |
| Linux | aarch64 | later |

Android is not a target even though it uses the Linux kernel.
