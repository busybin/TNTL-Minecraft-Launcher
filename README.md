# mc-launcher (working title)

A Minecraft launcher for **Windows and Linux**, built from scratch. Rust core,
headless CLI and a Tauri 2 desktop shell.

Status: the core installs vanilla, Fabric, Quilt, Legacy Fabric, Forge and
NeoForge versions from the official upstreams and launches them, including
legacy versions before 1.13. Mods and their required
dependencies can be installed from Modrinth; modpacks, resource packs and
shaders are supported too. The desktop shell also manages worlds, servers,
crash reports, screenshots, instance archives and per-instance settings.
Tested end to end on Linux with 1.20.1, through both the CLI and the desktop
shell.

- Rust workspace in `crates/`; the CLI is `mlc-cli`, binary `mlc`; the shared
  service layer is `mlc-app`.
- Desktop shell: Tauri 2 + Vue 3 under `apps/desktop`.
- Official upstream sources only. No Chinese mirrors, no mirror picker, no
  region detection. See [`docs/02-endpoints.md`](docs/02-endpoints.md).
- Scope: [`docs/00-scope.md`](docs/00-scope.md)
- Architecture: [`docs/01-architecture.md`](docs/01-architecture.md)
- Development workflow: [`docs/05-workflow.md`](docs/05-workflow.md)

## Try it

Desktop shell (needs `webkit2gtk-4.1`, Node and Rust):

```sh
cd apps/desktop
pnpm install
pnpm tauri dev
```

Or use the CLI:

```sh
cargo run -p mlc-cli -- install 1.20.1     # download from Mojang and create an instance
cargo run -p mlc-cli -- verify 1.20.1      # every file is present and hashed
cargo run -p mlc-cli -- launch 1.20.1
cargo run -p mlc-cli -- loaders 1.20.1     # Fabric builds published for 1.20.1
cargo run -p mlc-cli -- install 1.20.1 --loader fabric   # instance 1.20.1-fabric
cargo run -p mlc-cli -- install 1.20.1 --loader forge    # installer based loaders too
cargo run -p mlc-cli -- install 1.21.1 --loader neoforge # needs Java 21
cargo run -p mlc-cli -- install 1.8.9 --loader legacyfabric
cargo run -p mlc-cli -- java --offers                     # Mojang runtimes and Temurin JDKs
cargo run -p mlc-cli -- java --install adoptium-21
cargo run -p mlc-cli -- mods 1.20.1-fabric               # list, --disable / --enable
cargo run -p mlc-cli -- search sodium --instance 1.20.1-fabric
cargo run -p mlc-cli -- add iris 1.20.1-fabric           # also installs required dependencies
cargo run -p mlc-cli -- updates 1.20.1-fabric            # mods; --kind resourcepack|shader for the rest
cargo run -p mlc-cli -- content 1.20.1-fabric --kind resourcepack   # list, --enable / --disable one
cargo run -p mlc-cli -- modpack ./pack.mrpack            # new instance from a .mrpack
cargo run -p mlc-cli -- pack 1.20.1-fabric               # newer build of the pack, --apply
cargo run -p mlc-cli -- worlds 1.20.1-fabric             # list worlds, --backup/--import/--delete
cargo run -p mlc-cli -- add-file 1.20.1-fabric mod.jar   # --kind resourcepack|shader for zips
cargo run -p mlc-cli -- duplicate 1.20.1-fabric copy     # copy an instance
cargo run -p mlc-cli -- export 1.20.1-fabric -o pack.mrpack
cargo run -p mlc-cli -- archive 1.20.1-fabric -o inst.zip
cargo run -p mlc-cli -- import-archive inst.zip --name copy
cargo run -p mlc-cli -- servers 1.20.1-fabric            # --add "Name|host:port" / --remove INDEX
cargo run -p mlc-cli -- crashes 1.20.1-fabric            # --show FILE / --delete FILE
cargo run -p mlc-cli -- screenshots 1.20.1-fabric        # --delete FILE
cargo run -p mlc-cli -- disk 1.20.1-fabric               # sizes of the instance and shared files
cargo run -p mlc-cli -- cleanup 1.20.1-fabric            # remove logs, crash reports and natives
cargo run -p mlc-cli -- meta 1.20.1-fabric --group Packs --notes "..." --icon icon.png
```

The interface ships in English and Chinese; pick the language under Settings.

The data directory defaults to the platform data dir (`~/.local/share/mc-launcher`
on Linux, `%APPDATA%\mc-launcher` on Windows). Override it with `--root` or
`MLC_ROOT`. `mlc import <path-to-.minecraft>` registers an existing installation
instead of downloading.

## License

Free software under the GNU General Public License v3.0 or later. See
[`LICENSE`](LICENSE) and [`docs/03-licensing.md`](docs/03-licensing.md).
The name and logo are covered separately by [`TRADEMARK.md`](TRADEMARK.md).

Only Windows and Linux are supported; this project is not affiliated with
Mojang Studios or Microsoft.
