# mc-launcher (working title)

A Minecraft launcher for **Windows and Linux**, built from scratch. Rust core,
headless CLI first; the Tauri 2 desktop shell comes later.

Status: the core can install a vanilla version from the official Mojang sources
and launch it. The CLI has been tested end to end on Linux with 1.20.1. The GUI
does not exist yet.

- Rust workspace in `crates/`; the CLI is `mlc-cli`, binary `mlc`.
- Desktop shell: Tauri 2 + Vue 3 under `apps/desktop` (not scaffolded yet).
- Official upstream sources only. No Chinese mirrors, no mirror picker, no
  region detection. See [`docs/02-endpoints.md`](docs/02-endpoints.md).
- Scope: [`docs/00-scope.md`](docs/00-scope.md)
- Architecture: [`docs/01-architecture.md`](docs/01-architecture.md)
- Development workflow: [`docs/05-workflow.md`](docs/05-workflow.md)

## Try it

```sh
cargo run -p mlc-cli -- install 1.20.1     # download from Mojang and create an instance
cargo run -p mlc-cli -- verify 1.20.1      # every file is present and hashed
cargo run -p mlc-cli -- launch 1.20.1
```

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
