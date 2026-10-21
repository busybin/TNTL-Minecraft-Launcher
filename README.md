# mc-launcher (working title)

A Minecraft launcher for **Windows and Linux**. Pre-alpha: the repository is a
skeleton, nothing runs yet.

- Rust workspace in `crates/`; the headless CLI is `mlc-cli`.
- Desktop shell: Tauri 2 + Vue 3 under `apps/desktop` (to be scaffolded).
- Official upstream sources only. No Chinese mirrors, no mirror picker, no
  region detection. See [`docs/02-endpoints.md`](docs/02-endpoints.md).
- Scope: [`docs/00-scope.md`](docs/00-scope.md)
- Architecture: [`docs/01-architecture.md`](docs/01-architecture.md)
- Development workflow: [`docs/05-workflow.md`](docs/05-workflow.md)

## License

GPL-3.0-or-later. See [`LICENSE`](LICENSE) and [`docs/03-licensing.md`](docs/03-licensing.md).
