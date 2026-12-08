# CortexMD

A local-first knowledge base for people and AI agents. Notes are plain `.md` files with YAML frontmatter on your own disk, edited in a Notion-style block editor and readable by any agent or text editor.

> **Status:** early development (Phase 1 of the [roadmap](docs/agent/PLAN.md#6-phased-execution-roadmap)). The Linux and Windows desktop app edits a local vault. Sync, the MCP server, mobile apps and shared spaces come in later phases.

## Why

- **Your files, in plain Markdown.** Every note is a `.md` file in a normal folder. You can open, grep, version or back up the vault with any tool, and nothing is locked in a database.
- **Agents are first-class.** The same files are written by AI agents through MCP (Phase 2), with compare-and-swap writes and a three-way merge so human and agent edits never clobber each other.
- **Offline first.** Editing, search, history and restore all work against the local vault with no network.
- **Safe writes.** Every change goes through one writer that uses atomic renames, fsync and a redo journal, so a crash leaves each operation all-or-nothing. Every overwritten version is kept for 30 days and can be restored.

## Features today

- Block editor (Tiptap v3) with a `/` menu, drag handles, a block menu, and keyboard block moves
- Headings, lists and to-dos, quotes, callouts (`> [!INFO]`), tables, code, KaTeX math, `[[wikilinks]]` and `![[file]]` embeds, all stored as canonical Markdown that round-trips byte for byte
- Frontmatter property bar
- Full-text search and a command palette (`Ctrl/⌘+K`)
- Note history with a diff view and one-click restore
- Searchable text from attached PDFs and Office files, extracted in a sandboxed helper process

## Getting started

### Prerequisites

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) 24 and [Yarn](https://classic.yarnpkg.com) 1
- The [Tauri 2 system dependencies](https://tauri.app/start/prerequisites/) for your OS. On Debian or Ubuntu:

  ```sh
  sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev
  ```

### Run the desktop app

```sh
yarn install
yarn tauri dev
```

The app opens the vault at `~/CortexMD` (`%USERPROFILE%\CortexMD` on Windows), creating it on first launch. App state (search index, history, journal) lives in the vault's hidden `.cortex/` folder and is rebuilt or replayed on startup.

### Build a release bundle

```sh
yarn tauri build
```

## Development

| Task | Command |
| --- | --- |
| Frontend tests | `yarn test` (or `yarn test:watch`) |
| Rust tests | `cargo test --workspace` |
| Lint | `yarn lint` and `cargo clippy --workspace --all-targets -- -D warnings` |
| Format | `yarn format` and `cargo fmt --all` |
| Text-extraction helper | `yarn sidecar` (run automatically by `yarn tauri dev`) |

Run all of these before pushing: CI runs only for releases (a pushed `v*` tag or a run by hand), where it builds the installers and runs the `vault-core` tests on Windows, and on macOS when asked.

### Project layout

```text
crates/vault-core/   Rust domain library: parsing, paths, VaultWriter, journal, index, merge, history
src-tauri/           Tauri 2 desktop shell: thin commands over vault-core
src/                 React + Tailwind + Tiptap frontend (plain JavaScript)
  editor/            Markdown codec, editor extensions, block and slash commands
    components/      Note editor, block menus, property bar, pickers
  calendar/          Calendar views and event edits
  vault/             Calls into the desktop app, vault switching, device storage
  pages/             Per-page state (pins, recents, folds, fonts) and the note tree
  sidebar/           Sidebar, breadcrumbs, page menu, bin
  panels/            Palette, search, history, settings, conflict compare
  ui/                Shared primitives: popovers, segmented control, FLIP moves
docs/agent/          Plan and design specs
```

`vault-core` is the only code that parses, indexes, merges or writes vault files, and `src/editor/markdownCodec.js` is the only code that serializes a note body. Everything else calls into those two.

## Documentation

- [Project plan](docs/agent/PLAN.md): goals, stack, scope cuts and roadmap
- [Vault and schema](docs/agent/01-vault-and-schema.md): folder layout, frontmatter, review and embed formats
- [MCP and server](docs/agent/02-mcp-and-server.md): agent tools, index, sync protocol
- [Native client and UI](docs/agent/03-native-client-ui.md): write path guarantees, editor, views
- [GitHub](docs/agent/04-github.md), [Operations](docs/agent/05-operations.md), [Collaboration](docs/agent/06-collaboration.md)
