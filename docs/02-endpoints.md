# Network endpoints

All hosts are defined in `mlc-source`. Adding a host requires updating this
document and `scripts/check-endpoints.sh`.

## Policy

- Official sources only. There is no mirror list, no source picker and no
  region detection.
- The launcher must work from a normal internet connection. Proxy settings are
  user-selectable (direct, environment, HTTP or SOCKS5) and apply to every
  request the launcher makes.
- Every artifact is verified against the hash published by its source.
- No request is made before the user asks for it, except the optional update
  check.

## Allowed

### Mojang

| Host | Purpose |
|---|---|
| `piston-meta.mojang.com` | version manifest and version JSON |
| `launchermeta.mojang.com` | legacy manifest (only if a legacy version is requested) |
| `piston-data.mojang.com` | client jar and data files |
| `launcher.mojang.com` | legacy client jars |
| `libraries.minecraft.net` | game libraries |
| `resources.download.minecraft.net` | asset objects |
| `api.minecraftservices.com` | profile, entitlements |

### Microsoft / Xbox

| Host | Purpose |
|---|---|
| `login.microsoftonline.com` | OAuth |
| `login.live.com` | OAuth (legacy flow) |
| `user.auth.xboxlive.com` | Xbox user token |
| `xsts.auth.xboxlive.com` | XSTS token |

### Loaders

| Host | Purpose |
|---|---|
| `meta.fabricmc.net`, `maven.fabricmc.net` | Fabric |
| `meta.legacyfabric.net`, `maven.legacyfabric.net` | Legacy Fabric (1.8–1.13.2) |
| `meta.quiltmc.org`, `maven.quiltmc.org` | Quilt |
| `maven.minecraftforge.net`, `files.minecraftforge.net` | Forge |
| `maven.neoforged.net` | NeoForge |
| `repo.spongepowered.org` | Mixin artifacts referenced by Forge |

Forge and NeoForge are installed by running the processors of their official
installer jars. Those processors fetch their own tooling from the same maven
hosts and mojmaps from the Mojang hosts listed above.

### Content

| Host | Purpose |
|---|---|
| `api.modrinth.com`, `cdn.modrinth.com` | Modrinth |
| `api.modpacks.ch`, `dist.modpacks.ch`, `edge.forgecdn.net` | FTB modpacks (catalogue and pack files) |
| `api.curseforge.com`, `media.forgecdn.net` | CurseForge |

### Runtime and updates

| Host | Purpose |
|---|---|
| `api.adoptium.net` | Eclipse Temurin JDK download (optional runtimes) |
| `api.github.com`, `github.com`, `objects.githubusercontent.com` | release metadata and self-update |

## Forbidden

These hosts must never appear in the source tree:

```
an external service2.bangbang93.com
mod.an external service.top
a regional mirror
an external service.8mi.tech
an external service.glavo.site
an external service.github.io
an external service.cn
an external service.glavo.site
ipwho.is
```

Also forbidden: any time-zone or GeoID based region check, e.g. `the local zone`,
`the region lookup`, `country_code`.

## Future

CurseForge requires an API key and has terms of use. Until a key is available,
CurseForge support is disabled and Modrinth remains the only content source.
