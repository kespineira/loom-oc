# Contributing to Loom

Thanks for your interest in contributing! Loom is a small, opinionated tool, but pull requests, bug reports, and ideas are very welcome.

## Code of conduct

Be kind, be patient, assume good intent. Loom follows the spirit of the [Contributor Covenant](https://www.contributor-covenant.org/). Harassment or disrespectful behavior in issues, PRs, or discussions is not tolerated.

## Ways to contribute

- **Report a bug** — open an [issue](https://github.com/kespineira/loom-oc/issues/new) with reproduction steps, your macOS version, and the Loom version (`Loom → About` or the `.dmg` filename).
- **Suggest a feature** — open an issue describing the use case before writing code, especially for anything bigger than a small UX tweak. It saves both of us time.
- **Submit a PR** — fixes, small improvements, and docs are welcome with no prior discussion. For larger changes, please open an issue first.
- **Improve docs** — typo fixes, clearer wording, missing context. Just open a PR.
- **Report a vulnerability** — please follow [`SECURITY.md`](SECURITY.md) instead of opening a public issue.

## Development setup

The full setup, run, build, and verify commands live in the [README](README.md#development). The short version:

```sh
pnpm install
pnpm tauri:dev
```

Before pushing, run the local verification suite:

```sh
pnpm check
pnpm test
pnpm build
cd src-tauri && cargo test --lib
cd src-tauri && cargo fmt --all -- --check
cd src-tauri && cargo clippy --all-targets -- -D warnings
```

CI (`.github/workflows/ci.yml`) runs the same checks plus `pnpm audit` and `cargo audit`. Anything that's red locally will be red on CI.

## Coding standards

- **TypeScript / Svelte** — formatted with Prettier, linted with ESLint. `pnpm format` and `pnpm lint:fix` should leave the tree clean.
- **Rust** — `cargo fmt` for formatting, `cargo clippy -- -D warnings` for lint. CI fails on any warning.
- **Schema-driven types** — never edit `src/lib/schema/opencode.ts` by hand. Regenerate it with `pnpm schema:fetch` if the upstream OpenCode schema changes.
- **No silent overwrites** — any code path that writes to a user's config file must respect the existing revision check and `.bak` flow in `src-tauri/src/config.rs`.

## Commit messages

Loom uses [Conventional Commits](https://www.conventionalcommits.org/). Common prefixes:

- `feat:` — a new user-facing feature
- `fix:` — a bug fix
- `chore:` — maintenance, deps, version bumps
- `docs:` — documentation only
- `refactor:` — code change that's not a feature or a fix
- `test:` — adding or fixing tests
- `ci:` — CI / release pipeline changes

Use a scope when it helps, e.g. `feat(ui):`, `fix(schema):`, `ci(release):`. Keep the subject under ~70 characters and the body wrapped at ~100.

## Pull requests

1. Fork the repo and create a topic branch from `main`.
2. Make your change. Keep PRs focused — one logical change per PR.
3. Run the local verification suite (above).
4. Push and open a PR. Describe what changed and why; link any related issue.
5. CI must be green before review. If CI fails for an infrastructure reason (e.g., a flaky audit), say so in the PR.

Reviewers may ask for changes — that's normal. Force-push fixups onto your branch; it'll get squashed on merge.

## Versioning and releases

Loom follows semver. Three files have to agree on the version:

- `package.json`
- `src-tauri/Cargo.toml`
- `src-tauri/tauri.conf.json`

Use `pnpm version:bump <version>` to update all three at once. Releases are cut by pushing a `v*` tag — see the [Release](README.md#release) section in the README.

## Questions?

Open a discussion or an issue. There's no hidden contributor channel — everything happens in the open on GitHub.
