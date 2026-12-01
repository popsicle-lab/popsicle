# macOS DMG packaging (unsigned MVP)

## Contents

| Item | Purpose |
|---|---|
| `popsicle` | CLI binary; **embeds intent-coder** (ADR-017) and the web UI (`popsicle ui`, ADR-038) |
| `intent` | [intent-lang](https://github.com/popsicle-lab/intent-lang) CLI from `packaging/intent-lang-pin.toml` (v0.1.1+ bundles Z3) |
| `Install CLI.command` | Copies `popsicle` + `intent` to `~/.local/bin` |

There is **no** separate `intent-coder/` folder on the DMG volume. On `popsicle init`
in a new project, the CLI extracts the bundled module into
the state directory's `cache/modules/intent-coder/` automatically.

## Pin file

Release assets are pinned in [`packaging/intent-lang-pin.toml`](../intent-lang-pin.toml).
DMG build downloads the matching macOS asset:

| `POPSICLE_DMG_ARCH` | GitHub asset |
|---|---|
| `aarch64` | `intent-macos-aarch64` |
| `x86_64` | `intent-macos-x86_64` |

The runtime uses the installed `intent` binary.

## Build (local)

```bash
chmod +x packaging/macos/fetch-intent.sh
make build-dmg
```

Requires: macOS, Xcode CLI tools (`hdiutil`), Node 18+, Rust, network access to fetch intent-lang release.

Fetch only (smoke test):

```bash
POPSICLE_DMG_ARCH=aarch64 bash packaging/macos/fetch-intent.sh
```

## First open (unsigned)

The DMG is a **folder image**, not a wizard installer — mount it, then double-click **Install CLI.command**
(if macOS blocks it: **Right-click → Open** once). It copies `popsicle` and `intent` to `~/.local/bin`,
ensures `~/.popsicle/` exists and appends `~/.local/bin` to `PATH` in `~/.zshrc` when needed.
Open the web UI from any project directory with `popsicle ui`.

Verify intent after install:

```bash
intent --version
popsicle tool run intent-validate path=products format=text
```

## Multi-project

After CLI install:

```bash
cd ~/my-project && popsicle init
popsicle project add ~/my-project
popsicle project use my-project
popsicle issue list
```

Use `--project <path>` or `POPSICLE_PROJECT` to override the default workspace.
