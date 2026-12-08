import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

// Wrappers over the shared-space commands (docs/06 §2, §5–§8; src-tauri). A space is named
// by its slug; its pages by `space:<slug>:<path>` (sides.js). Failures reject as vault.js
// commands do; show them through `errorMessage`. Times are unix seconds.

// The spaces this device has, as last known: `[{ slug, name, role, agents, archived,
// members }]`, `role` 'owner', 'editor' or 'viewer', `agents` 'read_write', 'read_only' or
// 'none', `members` how many there are.
export const listSpaces = () => invoke('list_spaces')

// Calls `handler()` when the spaces list changed; read it again with `listSpaces`.
// Resolves to a function that stops listening.
export const onSpacesChanged = (handler) => listen('spaces-changed', () => handler())

// A new space with this user as owner; resolves to the space.
export const createSpace = (name) => invoke('create_space', { name })

export const renameSpace = (slug, name) => invoke('rename_space', { slug, name })

export const setSpaceAgents = (slug, agents) => invoke('set_space_agents', { slug, agents })

export const deleteSpace = (slug) => invoke('delete_space', { slug })

// Makes member `user` the owner; this user becomes an editor.
export const transferSpace = (slug, user) => invoke('transfer_space', { slug, user })

// `[{ user, name, email, role, guest }]`.
export const spaceMembers = (slug) => invoke('space_members', { slug })

// Adds someone by account (`user`) or by `email` (with an optional `name`) as `role`
// ('editor' or 'viewer'). Resolves to `{ member, invite }`, `invite` null for someone with an
// account, else `{ code, emailed, link }` for the guest account it made.
export const addSpaceMember = (slug, { user, email, name }, role) =>
  invoke('add_space_member', { slug, user, email, name, role })

export const setSpaceRole = (slug, user, role) => invoke('set_space_role', { slug, user, role })

export const removeSpaceMember = (slug, user) => invoke('remove_space_member', { slug, user })

// Moves the Server page at `path` with its sub-pages into a new space named `name`
// (docs/06 §6), copying first; running it again after an interruption resumes. Resolves to
// the space.
export const makeSpace = (path, name) => invoke('make_space', { path, name })

// Copies the space under a new Server page named after it, then archives it.
export const spaceToPersonal = (slug) => invoke('space_to_personal', { slug })

// Calls `handler({ done, total })` as Make into a space… or Move back to personal… copies
// pages. Resolves to a function that stops listening.
export const onSpaceCopyProgress = (handler) =>
  listen('make-space-progress', (event) => handler(event.payload))

// The 50 newest changes before commit `before` (the newest when left out), newest first:
// `[{ commit, at, path, user, name, actor }]`, `path` as the app names pages.
export const spaceChanges = (slug, before) => invoke('space_changes', { slug, before })

// What the change at `commit` did to the space page at `path`, from the server's history:
// `{ before, after, hunks }`, `before` null where it made the page and `after` null where it
// deleted it; `hunks` as `compareVersion` gives them, `removed` lines only before and
// `added` lines only after.
export const spaceChangeVersions = (path, commit) =>
  invoke('space_change_versions', { path, commit })

// Says which space page is being edited here (`null`: none), so its other members see it.
export const setEditing = (path) => invoke('set_editing', { path })

// Who is editing which page of the space now: `[{ path, users: [{ user, name }] }]`.
export const spacePresence = (slug) => invoke('space_presence', { slug })

// Calls `handler({ slug, path, users })` whenever who is editing a page changes. Resolves to
// a function that stops listening.
export const onPresence = (handler) => listen('presence', (event) => handler(event.payload))

// Calls `handler({ slug, name, kept })` when a space was taken away from this device, `kept`
// counting the files with unsynced edits moved to `orphaned/<slug>/`. Resolves to a
// function that stops listening.
export const onSpaceRemoved = (handler) =>
  listen('space-removed', (event) => handler(event.payload))
