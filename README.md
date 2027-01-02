<div align="center">

# CortexMD

**A local-first knowledge base for people and AI agents.**

Your notes are plain Markdown files on your own disk. You edit them in a Notion-style block editor, and any agent or text editor can read them too.

![Version](https://img.shields.io/badge/version-0.8.1-5b5bd6)
![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20Android-555)
![License](https://img.shields.io/badge/license-MIT-blue)
![Status](https://img.shields.io/badge/status-early%20development-orange)

[Features](#features) · [Install](#install) · [Self-hosting](#self-hosting) · [Agents](#working-with-agents) · [Building](#building-from-source)

<img src="docs/screenshots/04-page-art.png" alt="A CortexMD page with a cover image, an icon and the page tree in the sidebar" width="860">

</div>

## Why CortexMD?

- **Your files, in plain Markdown.** Every page is a `.md` file with YAML frontmatter in a normal folder. You can open, grep, version or back up your vault with any tool, and no database locks your notes in.
- **Agents are first-class.** AI agents work on the same files through MCP. Their writes are compare-and-swap, and a three-way merge means a person's edit and an agent's edit never overwrite each other.
- **Offline first.** Editing, search, history and restore all work on the local vault, with no network.
- **Safe writes.** Every change goes through a single writer that uses atomic renames, fsync and a redo journal, so a crash can never leave a change half-made. Every overwritten version is kept for 30 days and can be restored.
- **Yours to host.** Sync and sharing run on a small server you deploy yourself. No third-party cloud is involved.

## Features

| | |
| --- | --- |
| **Editor** | Block editor with a `/` menu, drag handles and block moves. It handles headings, to-dos, callouts, tables, code, math, `[[wikilinks]]` and `![[file]]` embeds, all saved as Markdown that round-trips byte for byte. |
| **Databases** | Any page's sub-pages can be shown as a Table, Board, Gallery or Calendar, with filters, sorts and properties stored in frontmatter. |
| **Tasks and calendar** | Tasks from every page in one list, with due dates. A Month, Week and Agenda calendar built from date properties. |
| **Search** | Full-text search and a command palette (`Ctrl/⌘+K`), including text from attached PDFs and Office files. A sandboxed helper process extracts that text. |
| **History** | Every version of a page, with a diff view and one-click restore. When two edits conflict, you compare them side by side. |
| **Sync and sharing** | Pages sync through your own server. Spaces let you work on pages with others, and you can share a single page or publish a read-only public link. |
| **Phone** | A native Android app with the same editor, search and tasks. |

<details>
<summary><b>More screenshots</b></summary>
<br>

| | |
| --- | --- |
| <img src="docs/screenshots/10-kanban.png" alt="Board view"> | <img src="docs/screenshots/12-calendar.png" alt="Calendar view"> |
| <img src="docs/screenshots/08-palette-search.png" alt="Command palette"> | <img src="docs/screenshots/15-conflict-compare.png" alt="Comparing two versions of a page"> |
| <img src="docs/screenshots/11-views-gallery.png" alt="Gallery view"> | <img src="docs/screenshots/14-share.png" alt="Sharing a page"> |

<p align="center">
  <img src="docs/screenshots/19-phone-page.png" alt="A page on the phone" width="220">
  <img src="docs/screenshots/21-phone-tasks-board.png" alt="Tasks on the phone" width="220">
</p>

</details>

## Install

Download the latest release from the [Releases](https://github.com/pawtaetoe/CortexMD/releases/latest) page:

| Platform | File |
| --- | --- |
| Linux | `.AppImage`, or `.tar.gz` |
| Windows | Installer (`.exe`), or portable `.zip` |
| Android | `.apk` |

On first launch the app opens a vault at `~/CortexMD` (`%USERPROFILE%\CortexMD` on Windows), creating it if needed. You can choose another folder later. The app keeps its state (search index, history, journal) in the vault's hidden `.cortex/` folder. It rebuilds or replays that state on startup, so you can delete the folder safely.

## Self-hosting

The app works without a server. To sync between devices or share with others, run `cortex-server` with Docker. The [`deploy/`](deploy) folder has ready-made Compose files for three setups:

| Setup | Use it when |
| --- | --- |
| [`deploy/caddy`](deploy/caddy) | You have a public DNS name. Caddy gets HTTPS certificates automatically. |
| [`deploy/cloudflare`](deploy/cloudflare) | You want a Cloudflare Tunnel, with no open ports. |
| [`deploy/tailscale`](deploy/tailscale) | Only your own devices should reach the server, over your tailnet. |

```sh
cd deploy/caddy
echo "CORTEX_DOMAIN=notes.example.com" > .env
docker compose up -d
```

Then, in the app, open **Settings → Server**, type the server's address and press **Continue**. A new server offers **Create admin account**. After that, everyone signs in with their email and password. Whoever reaches a new server first becomes its admin, so create the account straight after starting the server. You can also create the admin from the command line, which asks for the password:

```sh
docker compose exec server cortex-server init --admin <name> --email <email>
docker compose exec server cortex-server password <name>   # set or reset anyone's password
```

The image is `ghcr.io/pawtaetoe/cortex-server`. The comments in each Compose file cover email invites, public page links and off-site Git backups.

If you restore the server from a backup or set it up again, each device asks before it removes pages the server no longer has. You can put them back on the server or remove them, and nothing is removed until you choose. If a whole space or shared page is missing, you can copy its pages to your own instead. A device also asks when 10 or more pages were deleted elsewhere at once.

Prefer restoring the server's whole `/data` folder. A server set up again or rebuilt from the Git backup has no `.cortex` folder, so it can't tell which devices are only behind. Each of those keeps its old text of every page changed meanwhile as a conflict copy, which syncs to all devices. A full `/data` restore doesn't do this.

In two rare cases a restore can still lose an edit: on a page someone else shared with you, and on a device that hasn't synced for over 90 days. If other devices change the same page again before that device syncs, or the page was shared with you after the backup was made, it may replace or remove its page without asking. The old text stays in its page history for 30 days.

When you update, update the server first, then the apps in any order.

## Working with agents

The desktop app serves an MCP endpoint on `127.0.0.1` for agents on the same machine, such as Claude Code. Agents can search, read, create, patch and move pages, write session handoffs, and review a page with comments or suggested edits.

1. Open **Settings → Advanced → Agent access** and turn it on (port `47700` by default).
2. Click **Copy MCP config** and paste it into your agent's MCP settings.

The endpoint only accepts requests from loopback, and each request needs a bearer token that is kept in the OS credential store. Every agent write goes through the same writer as the editor. A write based on a stale copy of a page is refused, and the agent is told to read the page again, so it never overwrites what you are typing. Each page also has its own **Agent access** setting (in the page's `⋯` menu) that limits what agents may change on it.

The server offers the same tools over HTTPS at `/mcp`, so agents on other machines can use your synced pages.

## Building from source

### Prerequisites

- [Rust](https://rustup.rs) (stable)
- [Flutter](https://docs.flutter.dev/get-started/install) 3.47.9 (stable)
- [Node.js](https://nodejs.org) 24 and [Yarn](https://classic.yarnpkg.com) 1, only for the public-link web view (`src/webview`)
- On Debian or Ubuntu, the libraries for the Linux desktop build:

  ```sh
  sudo apt-get install clang cmake ninja-build pkg-config libgtk-3-dev libdbus-1-dev liblzma-dev
  ```

### Run

```sh
cd app
flutter run -d linux
```

### Release bundle

```sh
cd app && flutter build linux --release && cd ..
cargo build --release -p vault-core --bin cortex-extract
app/tool/package-linux.sh <version> dist
```

`flutter build windows` and `flutter build apk` build the other platforms. CI builds and packages each release from a pushed `v*` tag.

### Tests and checks

| Task | Command |
| --- | --- |
| App | `cd app && flutter analyze && flutter test` |
| Rust | `cargo test --workspace` |
| Web view | `yarn test` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` and `yarn lint` |
| Format | `cargo fmt --all` and `yarn format` |

CI runs only for releases, so run these before you push.

## Architecture

```text
crates/
  vault-core/          Parsing, paths, the single writer, journal, index, merge, history
  md-codec/            Markdown codec for note bodies (Rust, and WASM for the web view)
  app-core/            App logic: vaults, sync, spaces, GitHub, the local agent endpoint
  app-bridge/          app-core for Flutter, through flutter_rust_bridge
  cortex-mcp/          The MCP tool surface, shared by the app and the server
  cortex-server/       Self-hosted sync server and public links
  cortex-sync-client/  The app's side of sync
  github-sync/         GitHub issues mirror
  spell-check/         Spell checking for the editor
app/                   Flutter app for Linux, Windows and Android
src/webview/           Public-link web view (React + Tiptap), served by cortex-server
deploy/                Docker image and Compose files
docs/screenshots/      Screenshots
```

`vault-core` is the only code that parses, indexes, merges or writes vault files. The Flutter UI calls into Rust through `app-bridge`, so the app, the server and agents all use the same write path.

## Status

CortexMD is in early development. The file format and sync protocol may still change between releases, so keep backups of anything important.

## License

CortexMD is released under the [MIT License](LICENSE).
