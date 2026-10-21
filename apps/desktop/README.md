# Desktop shell

Not scaffolded yet. The core is built and tested first so the UI has a stable
contract.

Target: Tauri 2 + Vue 3 + TypeScript, Windows and Linux only.

```sh
cd apps
pnpm create tauri-app@latest desktop --template vue-ts --manager pnpm
```

After scaffolding:

- add `apps/desktop/src-tauri` to the workspace members only if it is a Cargo
  workspace member; otherwise keep it a separate Cargo project that depends on
  the `mlc-*` crates by path;
- remove every macOS bundle target and icon from `tauri.conf.json`;
- keep commands thin: validate input, start a job, return a job id;
- stream progress through Tauri events, not polling;
- no business logic in the frontend.
