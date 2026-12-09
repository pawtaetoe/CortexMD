# CortexMD

A local-first knowledge base for people and AI agents. Notes are plain `.md` files with YAML frontmatter on your own disk, edited in a Notion-style block editor and readable by any agent or text editor.

> **Status:** early development (see the [roadmap](docs/agent/PLAN.md#6-phased-execution-roadmap)). A native Flutter app for Linux, Windows and Android edits a local vault, syncs with your own server and shares spaces with others.

## Why

- **Your files, in plain Markdown.** Every note is a `.md` file in a normal folder. You can open, grep, version or back up the vault with any tool, and nothing is locked in a database.
- **Agents are first-class.** The same files are written by AI agents through MCP (Phase 2), with compare-and-swap writes and a three-way merge so human and agent edits never clobber each other.
- **Offline first.** Editing, search, history and restore all work against the local vault with no network.
- **Safe writes.** Every change goes through one writer that uses atomic renames, fsync and a redo journal, so a crash leaves each operation all-or-nothing. Every overwritten version is kept for 30 days and can be restored.

## Features today

- Block editor with a `/` menu, drag handles, a block menu, and keyboard block moves
- Headings, lists and to-dos, quotes, callouts (`> [!INFO]`), tables, code, KaTeX math, `[[wikilinks]]` and `![[file]]` embeds, all stored as canonical Markdown that round-trips byte for byte
- Frontmatter property bar
- Full-text search and a command palette (`Ctrl/⌘+K`)
- Note history with a diff view and one-click restore
- Searchable text from attached PDFs and Office files, extracted in a sandboxed helper process

## Getting started

### Prerequisites

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) 24 and [Yarn](https://classic.yarnpkg.com) 1
- [Flutter](https://docs.flutter.dev/get-started/install) 3.47.9 (stable)
- On Debian or Ubuntu, the Linux desktop build's libraries:

  ```sh
  sudo apt-get install clang cmake ninja-build pkg-config libgtk-3-dev libdbus-1-dev liblzma-dev
  ```

Node.js and Yarn are only needed for the public-link web view the server serves (`src/webview`).

### Run the app

```sh
cd app
flutter run -d linux
```

The app opens the vault at `~/CortexMD` (`%USERPROFILE%\CortexMD` on Windows), creating it on first launch. App state (search index, history, journal) lives in the vault's hidden `.cortex/` folder and is rebuilt or replayed on startup.

### Build a release bundle

```sh
cd app
flutter build linux --release
cd ..
cargo build --release -p vault-core --bin cortex-extract
app/tool/package-linux.sh <version> dist
```

`flutter build windows` and `flutter build apk` build the other platforms; CI packages each release (docs/agent/05-operations.md §1).

## Development

| Task | Command |
| --- | --- |
| App tests | `cd app && flutter analyze && flutter test` |
| Web view tests | `yarn test` (or `yarn test:watch`) |
| Rust tests | `cargo test --workspace` |
| Lint | `yarn lint` and `cargo clippy --workspace --all-targets -- -D warnings` |
| Format | `yarn format` and `cargo fmt --all` |
| Text-extraction helper | `cargo build -p vault-core --bin cortex-extract` |

Run all of these before pushing: CI runs only for releases (a pushed `v*` tag or a run by hand), where it builds the installers and runs the `vault-core` tests on Windows, and on macOS when asked.

### Project layout

```text
crates/vault-core/   Rust domain library: parsing, paths, VaultWriter, journal, index, merge, history
crates/md-codec/     The Markdown codec for note bodies, in Rust and as WASM for the web view
crates/app-core/     The app's logic: vaults, sync, spaces, GitHub, agent access
crates/app-bridge/   app-core for Flutter, through flutter_rust_bridge
crates/cortex-server/ The self-hosted sync server and public links
app/                 The Flutter app for Linux, Windows and Android
src/webview/         The public-link web view (React + Tiptap), served by cortex-server
docs/agent/          Plan and design specs
```

`vault-core` is the only code that parses, indexes, merges or writes vault files, and `md-codec` serializes note bodies for the app. The web view's editor has its own codec (`src/editor/markdownCodec.js`), held to the same output by shared fixtures (`src/editor/__tests__/fixtures`).

## Documentation

- [Project plan](docs/agent/PLAN.md): goals, stack, scope cuts and roadmap
- [Vault and schema](docs/agent/01-vault-and-schema.md): folder layout, frontmatter, review and embed formats
- [MCP and server](docs/agent/02-mcp-and-server.md): agent tools, index, sync protocol
- [Native client and UI](docs/agent/03-native-client-ui.md): write path guarantees, editor, views
- [GitHub](docs/agent/04-github.md), [Operations](docs/agent/05-operations.md), [Collaboration](docs/agent/06-collaboration.md)
