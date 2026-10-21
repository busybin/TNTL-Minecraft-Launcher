# Development workflow

## Toolchain

- Rust stable (see `rust-toolchain.toml`), `rustfmt` and `clippy`.
- Node 22 LTS and pnpm for the desktop frontend.
- Linux GUI build dependencies: `webkit2gtk-4.1`, `librsvg`, `libappindicator-gtk3`,
  `patchelf`, `pkgconf`, `openssl`, `base-devel`.
- Windows: WebView2 runtime (preinstalled on Windows 10/11) and the MSVC
  toolchain.

`scripts/setup-arch.sh` installs the Linux side on Arch-based distributions.
Other distributions map the same packages.

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p mlc-cli -- --help
```

The desktop app is scaffolded once, after P1, so the core is stable first:

```sh
cd apps && pnpm create tauri-app@latest desktop --template vue-ts --manager pnpm
```

## Build host

The GUI must be developed on a machine with a desktop session, because the
frontend loop is "edit, rebuild, look at the window". A headless host is fine for
core work, tests and CI; it cannot run Tauri or Minecraft.

Keep the Cargo target directory outside the source tree to make cleaning trivial:

```sh
export CARGO_TARGET_DIR="$HOME/target/mc-launcher"
```

On Linux, `mold` as the linker cuts link time substantially:

```sh
export RUSTFLAGS="-C link-arg=-fuse-ld=mold"
```

## Windows checks

Windows-specific code (paths, registry Java discovery, process creation flags,
WebView2) needs a real Windows machine or a CI runner. Do not assume a Linux
build proves Windows behaviour.

## Source layout

- `crates/mlc-*` — core. No UI dependencies, no global state.
- `apps/desktop` — Tauri shell and Vue frontend.
- `docs/` — architecture, scope, endpoints, licensing.
- `scripts/` — developer and CI helpers.

## Style

- Comments, documentation and commit messages in English.
- Keep comments sparse; explain why, not what.
- Commit subjects describe the root cause or the change, not the process.

## Network discipline

`scripts/check-endpoints.sh` fails on forbidden hosts and on region detection.
Run it before committing:

```sh
bash scripts/check-endpoints.sh
```
