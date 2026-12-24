# Repository Guidelines

`apkshed` is an OpenIDEA plugin (Rust → `wasm32-wasip2`, packaged as `.oiplugin`) that builds, deploys, and inspects Android apps on physical devices, emulators, and apksim targets.

## Project Structure & Module Organization

- `src/lib.rs` — plugin entry point, state, and host registration.
- `src/panel.rs`, `web/` — right-hand panel HTML, CSS, and JS served by the plugin.
- `src/adb.rs`, `src/gradle.rs`, `src/emulator.rs`, `src/apksim.rs`, `src/setup.rs` — device, build, emulator, and environment subsystems.
- `src/layout.rs`, `src/layout/` — layout inspection (JDWP and apksim capture); `src/history.rs` — saved snapshots and command history.
- `src/*.sh` — shell helpers run through the host shell permission.
- `web/` — UI assets; `design/` — static design canvases; `docs/adr/` — architecture decisions.
- `plugin.toml` — plugin metadata, permissions, and contributions; keep versions in sync with `Cargo.toml`.

## Build, Test, and Development Commands

- `cargo test --locked` — run the unit tests (embedded in `src/*.rs`).
- `openidea-plugin build` — compile the WASM plugin into `dist/`.
- `openidea-plugin pack --out ubed.apkshed-<version>.oiplugin` — package the plugin.
- `openidea-plugin check <package>` — validate the packaged `.oiplugin`.
- `cargo fmt --all` — format Rust source.

Requires the `wasm32-wasip2` target; CI installs the `openidea-plugin` CLI and runs the same commands.

## Coding Style & Naming Conventions

- Default `rustfmt` style, 4 spaces, no custom config.
- Rust uses `snake_case` functions and modules, `PascalCase` types; names follow `GLOSSARY.md` vocabulary (device, deploy target, variant).
- Shell scripts are small wrappers that quote paths and fail loudly.
- UI follows `DESIGN.md`: host `--openidea-*` variables with dark-palette fallbacks, sentence-case headings.

## Testing Guidelines

Tests live in `#[cfg(test)] mod tests` blocks beside the code they cover. Name them as behavior sentences, e.g. `reports_missing_adb`. Add tests for parsing, path handling, and state transitions; hardware-dependent flows are verified manually.

## Commit & Pull Request Guidelines

- Use short imperative subjects, optionally scoped (`panel: keep selection after refresh`).
- Keep commits focused; do not mix UI, Rust, and packaging changes without reason.
- Pull requests should explain the device/IDE scenario, list checks run, and mention permission or `plugin.toml` changes. CI (`cargo test`, build, pack, check) must pass.

## Security & Configuration Tips

- Only declare permissions in `plugin.toml` that a feature actually uses; document them in `README.md`.
- Layout snapshots under `.gradle/openidea-android-layouts` contain screenshots and view data.
- Never commit `.oiplugin` packages, `target/`, or `dist/`.
