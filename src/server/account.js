import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

// Wrappers over the account, Peers and join commands (src-tauri/src/account_commands.rs,
// peer_commands.rs, join_link.rs). The device token stays in Rust. Times are unix seconds.
// Failures reject as vault.js commands do; show them through `errorMessage`.

// A `cortexmd://join` link read and checked: `{ server, host, code }`; rejects with
// PATH_INVALID saying why it can't be used (as a non-HTTPS server).
export const readJoinLink = (link) => invoke('read_join_link', { link })

// The link opened from another app, once: `{ server, host, code }` or null; rejects saying
// why one that arrived can't be used.
export const takeJoinLink = () => invoke('take_join_link')

// Calls `handler()` when a link was opened from another app; take it with `takeJoinLink`.
// Resolves to a function that stops listening.
export const onJoinLink = (handler) => listen('join-link', () => handler())

// Pairs this device with the server at `url` using a link's code, after the user confirmed;
// resolves as vault.js `serverInfo`.
export const joinServer = (url, code, deviceName) =>
  invoke('join_server', { url, code, deviceName })

// Asks the server at `url` to email a sign-in link; rejects with POLICY_DENIED when it can't
// send email.
export const signIn = (url, email) => invoke('server_sign_in', { url, email })

// `{ user, name, email, admin, guest, deviceId, canEmail }`.
export const me = () => invoke('server_me')

// `[{ deviceId, name, createdAt, lastSeenAt, current }]`.
export const devices = () => invoke('server_devices')

// Revokes a device; for this one it signs out here and resolves to `serverInfo`, else null.
export const revokeDevice = (deviceId) => invoke('server_revoke_device', { deviceId })

// A code pairing another device as this user: `{ code, expiresAt }`.
export const deviceCode = () => invoke('server_device_code')

// `[{ id, name, createdAt, lastUsedAt }]`.
export const agentTokens = () => invoke('server_agent_tokens')

// `{ id, name, token }`, the only time the token is given.
export const createAgentToken = (name) => invoke('server_create_agent_token', { name })

export const revokeAgentToken = (id) => invoke('server_revoke_agent_token', { id })

// Admin only: `[{ user, name, email, admin, guest, devices, invitePending, createdAt }]`.
export const people = () => invoke('server_people')

// Admin only: an invite as `{ user, link, emailed }`, `link` the join link to copy.
export const invitePerson = (name, email) => invoke('server_invite_person', { name, email })
export const reinvitePerson = (user) => invoke('server_reinvite_person', { user })

export const promotePerson = (user) => invoke('server_promote_person', { user })
export const removePerson = (user) => invoke('server_remove_person', { user })

// `{ peers, kept }`: peers by name as `{ id, name, email, user, githubLogin }` (`user` their
// account on the server, `githubLogin` may be null); `kept` 'device' (no server), 'server',
// or 'saved' (the server's list as last read, while it isn't answering).
export const listPeers = () => invoke('peers_list')

// Resolves to the peer; rejects with ALREADY_EXISTS for an email already listed.
export const addPeer = (name, email, githubLogin) =>
  invoke('peer_add', { name, email, githubLogin: githubLogin || null })

// Changes the fields given (`{ name?, email?, githubLogin? }`; '' clears the username).
export const editPeer = (id, change) => invoke('peer_edit', { id, ...change })

export const removePeer = (id) => invoke('peer_remove', { id })

const WHEN = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// Unix seconds as the locale writes them; '' when missing.
export const whenText = (seconds) => (seconds ? WHEN.format(new Date(seconds * 1000)) : '')
