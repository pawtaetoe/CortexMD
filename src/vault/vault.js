import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { READ_ONLY_HINT } from '../pages/readOnlyHint.js'

// Thin wrappers over the Tauri vault commands (src-tauri/src/commands.rs).
// A page path names its side, `server:` in front for the Server side (sides.js); commands
// with no path take a `side`, 'local' or 'server'. Lists, search and the calendar span both.
// Failures reject with `{ code, message }`; `message` is safe to show and may be absent, so
// show failures through `errorMessage`.

// Every note as `{ path, title, icon, conflict }`; `conflict` is null, or for a conflict copy
// `{ original }`, the path of the note it was kept from, null once that is gone.
export const listNotes = () => invoke('list_notes')

// Resolves to `{ frontmatter, body, review, properties }`; `properties` is `null` when the
// frontmatter is not valid YAML.
export const readNote = (path) => invoke('read_note', { path })

// Resolves to `{ status: 'saved', note, merged }`, `{ status: 'conflict', note, copy }`
// or `{ status: 'deleted', copy }`.
export const saveNote = (path, base, frontmatter, body) =>
  invoke('save_note', { path, base, frontmatter, body })

// Applies `[key, value]` edits to the frontmatter block of the note at `path` (`null` removes
// a key) without touching any file. Resolves to `{ frontmatter, properties }`; rejects with
// FRONTMATTER_INVALID when an edit gives a known key the wrong shape.
export const setProperties = (path, frontmatter, edits) =>
  invoke('set_properties', { path, frontmatter, edits })

export const searchNotes = (query) => invoke('search_notes', { query })

// Other pages linking to the note at `path`, by title: `[{ path, title, snippet }]`, `snippet`
// the trimmed line holding the link.
export const linkedFrom = (path) => invoke('linked_from', { path })

// A page at the top of `side` titled `title` (Untitled when blank or left out), with any
// more frontmatter `properties` (`{ key: value }`) in the same write; resolves to
// `{ path, title }`.
export const createNote = (title, properties, side = 'local') =>
  invoke('create_note', { title, properties, side })

// Applies `[key, value]` edits (`null` removes a key) to the page at `path` as it is now, in
// one write that never leaves a conflict copy; resolves to its new rev.
export const editProperties = (path, edits) => invoke('edit_properties', { path, edits })

// Events and dated tasks on the days from `from` to `to` (`YYYY-MM-DD`, inclusive), and tasks
// not done and due before `today`, from the index (docs/01 §7): `{ events, tasks, overdue }`,
// events as `{ path, title, icon, date, end, time, endTime }` (`end` is `date` for one day,
// `time` null all day), tasks as `{ path, title, rev, line, text, date, done }` (`title` the
// page's, `line` 1-based in the file), overdue ones oldest first.
export const calendarRange = (from, to, today) => invoke('calendar', { from, to, today })

// Ticks (`done`) or unticks the task on `line` of the page at `path`, still at `rev`; resolves
// to the page's new rev, rejects with STALE_REV if the page changed since.
export const setTaskDone = (path, rev, line, done) =>
  invoke('set_task_done', { path, rev, line, done })

// New child of the note at `parent` (docs/01 §1), with `properties` as `createNote` takes
// them; resolves to `{ path, title }`.
export const createSubPage = (parent, title, properties) =>
  invoke('create_sub_page', { parent, title, properties })

// The path a new sub-page of `parent` titled `title` would get; nothing is written.
export const subPagePath = (parent, title) => invoke('sub_page_path', { parent, title })

// Takes blocks out of the note at `path`, loaded as `base`, in one commit with their new
// home (docs/03 §3): its body becomes `body`, and `blocks` (Markdown) go to `to`, either
// `{ kind: 'newPage', path, title }` with `path` from `subPagePath`, or `{ kind: 'note', path }`
// to append them there. Resolves to the note as written; rejects with STALE_REV if either
// note changed meanwhile.
export const moveBlocks = (path, base, body, blocks, to) =>
  invoke('move_blocks', { path, base, body, blocks, to })

// Calls `handler(paths)` with the notes another app changed, added or deleted (docs/03 §2,
// External Editors). Resolves to a function that stops listening.
export const onVaultChanged = (handler) =>
  listen('vault-changed', (event) => handler(event.payload))

// Moves the page at `path`, read as `base`, with its sub-pages inside the page at `parent`,
// or to the top level of `side` (the page's own when left out) when `parent` is null; links
// to them are rewritten (docs/01 §1). Resolves to `{ moves, notice }`: `moves` is
// `[{ from, to }]` for every moved page, empty if it was already there; rejects with
// STALE_REV if the page changed since `base`. A move to the other side copies the pages
// and their files there and bins the originals; it rejects with SERVER_OFFLINE, moving
// nothing, while the server doesn't answer, then syncs. `notice` is null once the server
// has the result, else says why it hasn't (the move stands, undone from the Bin).
export const movePage = (path, base, parent, side) =>
  invoke('move_page', { path, base, parent, side })

// Moves the page at `path`, read as `base`, with its sub-pages to the Bin; rejects with
// STALE_REV if it changed since.
export const binPage = (path, base) => invoke('bin_page', { path, base })

// The Bin of `side`, each side having its own, most recent first:
// `[{ id, path, title, subPages, binnedAt }]`, `binnedAt` in unix seconds.
export const listBin = (side = 'local') => invoke('list_bin', { side })

// Puts a Bin item of `side` back; resolves to its path, numbered if its name was taken.
export const restoreBinned = (id, side = 'local') => invoke('restore_binned', { id, side })

// Takes an item out of `side`'s Bin for good.
export const forgetBinned = (id, side = 'local') => invoke('forget_binned', { id, side })

// Copies a page with its sub-pages beside it; resolves to the copy's `{ path, title, icon }`.
export const duplicatePage = (path) => invoke('duplicate_page', { path })

// `{ modified, words }`: when the page last changed (unix seconds) and its word count.
export const pageInfo = (path) => invoke('page_info', { path })

// Shows the page's file in the system's file manager.
export const revealPage = (path) => invoke('reveal_page', { path })

// A note's history: `{ current, entries }`, where `current` is the file's hash now (`null`
// once deleted) and `entries` its earlier versions, newest first, as
// `{ hash, replacedAt, actor, restore, replacedBy }`: `replacedAt` in unix seconds, `actor`
// 'human', 'agent', 'sync' or 'outside' (another app), `restore` true when that write restored a past version, and
// `replacedBy` the hash it produced (`null` for a delete).
export const noteHistory = (path) => invoke('note_history', { path })

// What restoring `version` would change, as hunks of `{ kind, text }` lines: 'removed'
// lines are only in the note now, 'added' lines only in the version. `[]` when they match.
export const compareVersion = (path, version) => invoke('compare_version', { path, version })

// Writes `version` back as a new version over the note loaded as `base`; resolves to the
// note as saved. Rejects with code STALE_REV if the file changed since `base`.
export const restoreVersion = (path, base, version) =>
  invoke('restore_version', { path, base, version })

// What keeping the note at `other` as the one at `path` would change, as `compareVersion`
// hunks: 'removed' lines are only in `path`, 'added' lines only in `other`.
export const compareNotes = (path, other) => invoke('compare_notes', { path, other })

// Writes the conflict copy at `copy`, read as `copyBase`, over the note loaded as `base`, and
// moves the copy to the Bin, in one commit. Resolves to the note as saved; rejects with
// STALE_REV if either changed since.
export const keepCopy = (path, base, copy, copyBase) =>
  invoke('keep_copy', { path, base, copy, copyBase })

// Moves the conflict copy at `copy`, read as `copyBase`, to the Bin, keeping the note loaded
// as `base`. Rejects with STALE_REV if either changed since.
export const keepTheirs = (path, base, copy, copyBase) =>
  invoke('keep_theirs', { path, base, copy, copyBase })

// Review comment `id` on the note at `path`, still at `rev`: Accept Change puts its suggested
// text in place, Dismiss keeps the passage as it is, and a reply goes under it for the agent.
// Each resolves to the note as written; rejects with STALE_REV if it changed since.
export const acceptReview = (path, rev, id) => invoke('accept_review', { path, rev, id })
export const dismissReview = (path, rev, id) => invoke('dismiss_review', { path, rev, id })
export const replyReview = (path, rev, id, reply) =>
  invoke('reply_review', { path, rev, id, reply })

// An embedded file as `{ url, size, media }`, `src` named as `attachmentOf` gives it: an asset URL the webview may load, its bytes,
// and for an image or PDF its shown `{ width, height }` (null when unknown).
// Rejects with code NOT_FOUND when the file is gone.
export async function describeAttachment(src) {
  const { path, size, media } = await invoke('attachment_info', { src })
  return { url: convertFileSrc(path), size, media }
}

// Stores `bytes` and embeds the file in the note at `path`, still at `rev`, before body line
// `at` (`null` appends). `name` is the original file name, `null` for a pasted image.
// Resolves to `{ src, name, note }`; rejects with STALE_REV if the note moved on.
export const importAttachment = (path, rev, bytes, name, at) =>
  invoke('import_attachment', bytes, importHeaders({ path, rev, at, name }))

// Stores the image `bytes` and makes it the cover of the note at `path`, still at `rev`, in
// one vault commit. Resolves to `{ src, name, note }`; rejects with STALE_REV if the note
// moved on, or NOT_AN_IMAGE when the bytes are not one.
export const setCover = (path, rev, bytes, name) =>
  invoke('set_cover', bytes, importHeaders({ path, rev, name }))

// Where the raw-bytes commands store a file, in their one header.
function importHeaders(target) {
  return { headers: { 'x-cortex-import': encodeURIComponent(JSON.stringify(target)) } }
}

// Opens an embedded file, named as `describeAttachment` takes it, in the system's default app.
export const openAttachment = (src) => invoke('open_attachment', { src })

// Appends `- HH:MM text` to today's inbox page (docs/03 §5), on the Server side while it is
// open, else Local; resolves to the page's path.
export const capture = (text) => invoke('capture', { text })

// The pages inside the page at `path`, from the index (docs/03 §4 item 3), templates left
// out: `{ notes, more }`, `notes` by title as `{ path, title, icon, rev, properties }`
// (`properties` the frontmatter), `more` when the folder holds more than a view lists.
export const folderView = (path) => invoke('folder_view', { path })

// A top-level page titled `title` from the template at `template` (either side), its
// placeholders filled (docs/01 §1), on the Server side while it is open, else Local;
// resolves to `{ path, title }`.
export const newFromTemplate = (template, title) => invoke('new_from_template', { template, title })

// Today's inbox page, made from `templates/daily.md` when there is one, on the side capture
// uses; resolves to its path.
export const openToday = () => invoke('open_today')

// Desktop only: asks for a Notion "Markdown & CSV" export zip and imports it under a new
// import page (docs/03 §6), on the Server side while it is open, else Local. Resolves to null
// when the picker is cancelled, else `{ page, pages, unresolved, unsupported, leftOut }`:
// the import page's path, the pages imported, and how many links, blocks and files its report
// lists. Rejects with BUSY while another import runs.
export const importNotion = () => invoke('import_notion')

// Calls `handler({ done, total })` after each page an import writes. Resolves to a function
// that stops listening.
export const onNotionImportProgress = (handler) =>
  listen('notion-import-progress', (event) => handler(event.payload))

// Mobile only: captures what other apps shared to CortexMD meanwhile; resolves to the inbox
// pages they went to, `[]` when nothing waited.
export const captureShared = () => invoke('capture_shared')

// Mobile only: calls `handler()` each time the app comes back to the foreground. Resolves to
// a function that stops listening.
export const onAppResumed = (handler) => listen('app-resumed', () => handler())

// Settings → Server (docs/03 §4): `{ enabled, url, user, deviceId, active, tokenSaved }`,
// `active` while the Server side is open, `tokenSaved` false when there is no credential
// store, so pairing lasts this session.
export const serverInfo = () => invoke('server_info')

// Turns the server on or off at `url`; rejects with PATH_INVALID for an address that isn't
// https or a private tunnel's. A new address unpairs. Resolves as `serverInfo`.
export const setServer = (enabled, url) => invoke('set_server', { enabled, url })

// Pairs this device with the code `cortex-server pair` printed; resolves as `serverInfo`.
export const pairServer = (code, deviceName) => invoke('pair_server', { code, deviceName })

// `{ reach, state, lastSynced }`: `reach` 'online', 'offline', 'refused' (pair again), or
// null while the server is off or unpaired; `state` 'idle', 'syncing', 'updateRequired'
// (the server needs a newer CortexMD) or 'failed' (this device's copy failed); `lastSynced`
// unix seconds, null until a sync finishes this session. Asks the server first.
export const serverStatus = () => invoke('server_status')

// Syncs the Server side now, joining a sync under way, then resolves as `serverStatus`.
export const syncNow = () => invoke('sync_now')

// Calls `handler(status)`, as `serverStatus` gives it, whenever sync's status changes.
// Resolves to a function that stops listening.
export const onSyncStatus = (handler) => listen('sync-status', (event) => handler(event.payload))

// What launch opened: `{ status: 'open', root, name, unavailable, readOnly, network,
// renamed, tooLong, kept }` for a vault, `root` its folder as shown, `unavailable` the
// chosen folder that couldn't open (the default opened instead), `readOnly` true for a
// vault made by a newer CortexMD, `network` true if it is on a network drive, `renamed` the
// `{ from, to, linksUpdated }` pages opening it renamed to portable names, `tooLong` the
// paths of pages left out as their folders leave no room for a name, and `kept` the
// `{ path, reason }` pages that kept their names for another reason (`inUse`,
// `noPermission`, `noFreeName`, `failed`), each given once per launch.
// With no vault open, `{ status: 'failed', root, name, reason, missing }` for the folder that
// couldn't open: `reason` says why and what to do, `missing` if the folder isn't there.
// `unavailable` has the same fields. Asked once per window load, as the backend hands
// `renamed` over only once: StrictMode's second effect run shares the first answer.
let launchInfo = null
export const vaultInfo = () => (launchInfo ??= invoke('vault_info'))

// Shows the folder picker and checks the folder picked. Resolves to null if cancelled, else
// `{ status, ... }`: 'refused' with an error's `code` and `message` (show it through
// `errorMessage`), 'current' or 'ready' (a local vault) with `name`, or 'confirm' with
// `name`, `network` (it is on a network drive) and `folder`: 'vault', 'empty' or 'notes',
// the last with `notes` (Markdown files found) and `more` (there are more).
export const chooseVaultFolder = () => invoke('choose_vault_folder')

// Opens the folder `chooseVaultFolder` kept, in place of the open vault; resolves to the
// new vault as `vaultInfo` gives it, without `status`.
export const openChosenVault = () => invoke('open_chosen_vault')

// Tries again to open the folder that couldn't open at launch; resolves as `openChosenVault`.
export const reopenVault = () => invoke('reopen_vault')

// Shows the folder that couldn't open at launch in the system's file manager.
export const showUnavailableFolder = () => invoke('show_unavailable_folder')

// The vault folders opened on this device, most recent first: `[{ root, name, open,
// unavailable }]`, `open` for the open vault, `unavailable` why one can't open now, or null.
export const listVaults = () => invoke('list_vaults')

// Opens the listed vault at `root` in place of the open one; resolves as `openChosenVault`.
export const openKnownVault = (root) => invoke('open_known_vault', { root })

// Takes the vault at `root` off the list; its folder and notes stay as they are.
export const forgetVault = (root) => invoke('forget_vault', { root })

// The local MCP endpoint for agents on this device (docs/02 §6), as Settings shows it:
// `{ enabled, port, status, tokenSaved }`, `status` 'running', 'portInUse', 'off' or 'failed',
// `tokenSaved` false when there is no credential store, so the token lasts this session only.
export const agentAccessInfo = () => invoke('agent_access_info')

// Turns the endpoint on or off; resolves as `agentAccessInfo`.
export const setAgentAccess = (enabled) => invoke('set_agent_access', { enabled })

// Moves the endpoint to `port` (1024 to 65535) and restarts it; resolves as `agentAccessInfo`.
export const setAgentPort = (port) => invoke('set_agent_port', { port })

// Replaces the token, so agents need the config again; resolves as `agentAccessInfo`.
export const newAgentToken = () => invoke('new_agent_token')

// The MCP client config, token included, as JSON text for the clipboard.
export const agentMcpConfig = () => invoke('agent_mcp_config')

// Words for each error code (errorCodes.json, from vault-core's ErrorCode), shown when the
// backend sends a code without a message of its own.
export const ERROR_MESSAGES = {
  NOT_FOUND: 'That page or file isn’t there anymore. It may have been moved or deleted.',
  PATH_INVALID: 'That name or place can’t be used. Try a different name.',
  ALREADY_EXISTS: 'A page or file with that name is already there. Choose a different name.',
  POLICY_DENIED: 'This page’s write policy doesn’t allow that change. Change its policy first.',
  STALE_REV: 'This page changed in another app meanwhile. Try again on the version now shown.',
  AMBIGUOUS_QUOTE: 'That passage couldn’t be found once in the page. Quote a longer passage.',
  CONFLICT:
    'This page changed on another device too. Your version was kept as a conflict copy beside it.',
  RESYNC_REQUIRED:
    'This device was away from the server too long. CortexMD is syncing everything again.',
  TOO_LARGE: 'That file is over the 100 MB limit. Choose a smaller file.',
  NOT_AN_IMAGE: 'That file isn’t a PNG, JPEG, GIF, WebP or SVG image. Choose an image instead.',
  FRONTMATTER_INVALID:
    'This page’s properties are written in a way CortexMD can’t change safely. Edit them in the Markdown file.',
  IN_APP_FOLDER: 'That’s CortexMD’s own data folder. Choose the vault folder that holds it.',
  IN_VAULT: 'That folder is inside another vault. Choose that vault’s folder to open it.',
  HOLDS_VAULT: 'That folder holds another vault. Choose that vault’s folder, or one beside it.',
  READ_ONLY: READ_ONLY_HINT,
  FORMAT_UNREADABLE:
    'CortexMD can’t read this vault’s format file, .cortex/vault.json. Restore it from a backup or sync copy, then try again.',
  FILE_IN_USE: 'The file is open in another app. Close it there, then try again.',
  NOT_WRITABLE:
    'CortexMD can’t write to that file or folder. Check its permissions or Read-only setting, then try again.',
  REPO_NOT_ALLOWED: 'Agents can’t change that repository. Add it to the agent allowlist first.',
  INTERNAL:
    'CortexMD couldn’t read or write a file it needed. Try again, and restart CortexMD if it keeps happening.',
  NO_VAULT: 'No vault is open. Choose a vault folder, or restart CortexMD.',
  NOT_TEXT: 'That file isn’t plain text, so it can’t be edited here.',
  TOO_BROAD: 'Choose a folder inside your home folder, not the whole drive or home folder.',
  BUSY: 'A vault is already opening. Wait for it, then try again.',
  NOT_READABLE: 'CortexMD can’t read some files in that folder. Check their permissions.',
  SERVER_OFFLINE: 'The server isn’t answering. Check your connection, then try again.',
}

// Message for a rejected command: the backend's own, else the words for its code, else a
// fallback for unexpected failures.
export function errorMessage(error) {
  return error?.message ?? ERROR_MESSAGES[error?.code] ?? 'Something went wrong. Try again.'
}
