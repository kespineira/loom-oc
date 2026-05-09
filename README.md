<div align="center">
  <img src="src-tauri/icons/icon.png" width="128" alt="Loom logo" />
  <h1>Loom</h1>
  <p><strong>A visual config editor for <a href="https://opencode.ai">OpenCode</a>.</strong></p>
  <p>Edit your OpenCode JSON configuration without ever opening <code>~/.config/opencode/opencode.json</code> by hand.</p>
  <p>
    <a href="https://github.com/kespineira/loom-oc/actions/workflows/ci.yml"><img src="https://github.com/kespineira/loom-oc/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <a href="https://github.com/kespineira/loom-oc/releases/latest"><img src="https://img.shields.io/github/v/release/kespineira/loom-oc?display_name=tag&sort=semver" alt="Latest release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
    <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey" alt="Platform: macOS, Linux" />
    <img src="https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20SvelteKit-orange" alt="Built with Tauri 2 and SvelteKit" />
  </p>
</div>

---

Loom is a small desktop app that turns OpenCode's JSON config into a structured, validated UI. It tracks dirty state, shows you a diff before saving, validates against the upstream schema, and keeps a `.bak` backup so you never lose a working config.

<div align="center">
  <img src=".github/assets/screenshot.png" width="820" alt="Loom editors — Agents, Providers, MCP servers, and Permissions" />
</div>

> [!NOTE]
> Loom runs on macOS and Linux today. A Windows build is on the [Roadmap](#roadmap).

## Install

### macOS

#### Homebrew

```sh
brew tap kespineira/homebrew-tap
brew install kespineira/homebrew-tap/loom-oc
```

#### Installer script

```sh
curl -fsSL https://raw.githubusercontent.com/kespineira/loom-oc/main/install.sh | bash
```

#### Manual

Grab the latest `.dmg` from the [Releases page](https://github.com/kespineira/loom-oc/releases).

### Linux

The installer script also works on Linux — it drops an AppImage into `~/.local/bin/loom-oc` and registers a `.desktop` entry:

```sh
curl -fsSL https://raw.githubusercontent.com/kespineira/loom-oc/main/install.sh | bash
```

Make sure `~/.local/bin` is on your `PATH`.

#### Manual

Releases also include a Debian package and an RPM if you prefer system packaging:

```sh
# Debian / Ubuntu
sudo apt install ./loom-oc_<version>_amd64.deb

# Fedora / RHEL
sudo dnf install ./loom-oc-<version>-1.x86_64.rpm

# AppImage
chmod +x loom-oc_<version>_amd64.AppImage
./loom-oc_<version>_amd64.AppImage
```

Linux builds depend on `webkit2gtk-4.1` and `gtk-3` at runtime. The `.deb` declares them; for the AppImage on minimal distros you may need to install them manually.

## Features

- **Global and project scopes** with backend-resolved paths.
- **Visual editors** for settings, agents, providers, MCP servers, permissions, commands, and plugins.
- **Diff review before every save** — you see exactly what changes hit disk.
- **Schema validation** against the cached upstream OpenCode JSON Schema before writing.
- **Conflict detection** via file revisions, so external edits aren't overwritten silently.
- **Automatic `.bak` backup** before overwriting an existing config.
- **Undo / redo** and dirty-state tracking across the whole app.
- **Light and dark themes**, collapsible sidebar, and a `Cmd+K` command palette.
- **Auto-updates** through Tauri Updater (checks GitHub Releases on launch).

## Shortcuts

| Shortcut                       | Action                                                |
| ------------------------------ | ----------------------------------------------------- |
| `Cmd+K` / `Ctrl+K`             | Open the command palette                              |
| `Cmd+S` / `Ctrl+S`             | Validate and review save changes                      |
| `Cmd+Z` / `Ctrl+Z`             | Undo config change when focus is outside a text field |
| `Cmd+Shift+Z` / `Ctrl+Shift+Z` | Redo config change when focus is outside a text field |
| `Cmd+\` / `Ctrl+\`             | Toggle the sidebar                                    |
| `Cmd+1` through `Cmd+7`        | Jump between editor sections                          |
| `Esc`                          | Close dialogs                                         |

## Stack

- **SvelteKit 2 + Svelte 5** in SPA mode via `adapter-static`.
- **Tauri 2** as the desktop shell.
- **TypeScript** on the frontend.
- **Rust** backend commands for path resolution, JSON read/write, backups, and conflict checks.
- **`json-schema-to-typescript`** to compile the upstream OpenCode JSON Schema into `OpenCodeConfig` definitions.
- **Ajv 2020** for runtime schema validation.

## Layout

```text
src/
  routes/                 SvelteKit app shell
  lib/
    components/editors/   Visual OpenCode config editors
    components/ui/        Reusable UI primitives
    schema/               Cached schema, generated types, validation helpers
    stores/               Svelte stores
    tauri/commands.ts     Typed wrappers around invoke()
src-tauri/
  src/
    lib.rs                #[tauri::command] entry points
    paths.rs              XDG-aware config path resolution
    config.rs             JSON read/write, revisions, backups, conflict checks
scripts/
  fetch-schema.ts         Downloads opencode.ai/config.json and codegen
```

## Development

### Prerequisites

- Node.js (version pinned in [`.nvmrc`](.nvmrc) — currently 22, required by pnpm 11) and `pnpm`.
- Rust stable toolchain via `rustup`.
- Tauri 2 [system dependencies](https://tauri.app/start/prerequisites/).

### Setup

```sh
pnpm install
```

Schema generation runs before dev/build through `pnpm schema:fetch`. It downloads `https://opencode.ai/config.json`, caches it at `src/lib/schema/opencode.schema.json`, and emits typed bindings to `src/lib/schema/opencode.ts`. If the host is unreachable and there is no cached schema, the script falls back to a permissive `type OpenCodeConfig = Record<string, unknown>` stub so local development can continue.

### Run

```sh
pnpm tauri:dev      # full Tauri shell
pnpm dev            # frontend only, no Tauri shell
```

### Build

```sh
pnpm tauri:build    # full installer
pnpm build          # SvelteKit static bundle only
```

### Verify

```sh
pnpm check
pnpm test
pnpm build
cd src-tauri && cargo test --lib
```

If your Rust toolchain has formatting and lint components installed, also run:

```sh
cd src-tauri && cargo fmt --all -- --check
cd src-tauri && cargo clippy --all-targets -- -D warnings
```

### Scripts

| Script               | Description                                                     |
| -------------------- | --------------------------------------------------------------- |
| `pnpm dev`           | SvelteKit dev server                                            |
| `pnpm build`         | SvelteKit static build                                          |
| `pnpm check`         | `svelte-kit sync` plus `svelte-check`                           |
| `pnpm test`          | Vitest unit tests                                               |
| `pnpm schema:fetch`  | Fetch and regenerate `OpenCodeConfig` types                     |
| `pnpm version:check` | Verify version is aligned across the three sources of truth     |
| `pnpm version:bump`  | Bump version in `package.json`, `Cargo.toml`, `tauri.conf.json` |
| `pnpm tauri:dev`     | Tauri dev app                                                   |
| `pnpm tauri:build`   | Tauri release build                                             |

## Release

Releases are cut by pushing a `v*` tag, which triggers `.github/workflows/release.yml` to build a universal macOS bundle and Linux artifacts (`.deb`, `.rpm`, AppImage), publish them to the same GitHub Release, and bump the Homebrew tap.

```sh
pnpm version:bump 0.3.0
git commit -am "chore: bump v0.3.0"
git tag v0.3.0
git push origin main v0.3.0
```

CI runs `pnpm version:check` to fail fast if `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json` drift apart.

## Roadmap

- [x] Linux build (AppImage / `.deb` / `.rpm`)
- [ ] Windows build (`.msi`)
- [ ] In-app schema doc viewer
- [ ] Diff-aware merge when external edits are detected

Open to suggestions — see [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Contributing

Issues and pull requests are welcome. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) first — it covers dev setup, commit conventions, and the PR flow.

For security issues, **do not open a public issue**. See [`SECURITY.md`](SECURITY.md).

## License

[MIT](LICENSE) © Kevin Espiñeira
