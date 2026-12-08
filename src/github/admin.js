import { invoke } from '@tauri-apps/api/core'
import { readStored, writeStored } from '../vault/deviceStore.js'

// Wrappers over the GitHub Admin tier's commands (docs/agent/phase5b-plan.md, Command
// contract). Each reaches GitHub at once with the admin token; nothing is queued. `repo` is
// `owner/name`. Failures reject as vault.js's do; show them through `errorMessage`.

// What a phone's admin command rejects with until it's unlocked.
const LOCKED = 'Unlock to manage repositories.'

// The unlock running, shared so sections loading together ask only once.
let unlocking = null

// Runs `command`; a phone's lock asks to unlock, then tries once more. A cancelled unlock
// rejects with its own message.
export async function adminCall(command, args) {
  try {
    return await invoke(command, args)
  } catch (error) {
    if (error?.code !== 'POLICY_DENIED' || error.message !== LOCKED) throw error
    unlocking ??= invoke('github_admin_unlock').finally(() => {
      unlocking = null
    })
    await unlocking
    return invoke(command, args)
  }
}

// `{ token: 'none' | 'saved' | 'session', login, locked }`; never the token itself.
export const githubAdminInfo = () => invoke('github_admin_info')

// Those told whenever the admin token is saved or removed here.
const infoListeners = new Set()

// Calls `handler(info)` when the admin token changes; returns a function that stops it.
export function onAdminInfo(handler) {
  infoListeners.add(handler)
  return () => infoListeners.delete(handler)
}

const told = (info) => {
  infoListeners.forEach((handler) => handler(info))
  return info
}

// Keeps the admin token; resolves as `githubAdminInfo`. Refuses the work token's value.
export const setAdminToken = (token) => invoke('github_set_admin_token', { token }).then(told)

export const removeAdminToken = () => invoke('github_remove_admin_token').then(told)

// Repositories the admin token administers: `[{ name, private, description }]`.
export const adminRepos = () => adminCall('github_admin_repos')

// Repository settings.
export const repoSettings = (repo) => adminCall('github_admin_repo_settings', { repo })
export const updateRepo = (repo, changes) =>
  adminCall('github_admin_update_repo', { repo, changes })
export const setTopics = (repo, topics) => adminCall('github_admin_set_topics', { repo, topics })
export const archiveRepo = (repo) => adminCall('github_admin_archive', { repo })

// Collaborators and invitations; `role` 'read', 'triage', 'write', 'maintain' or 'admin'.
export const collaborators = (repo) => adminCall('github_admin_collaborators', { repo })
export const invitations = (repo) => adminCall('github_admin_invitations', { repo })
export const invite = (repo, login, role) => adminCall('github_admin_invite', { repo, login, role })
export const setRole = (repo, login, role) =>
  adminCall('github_admin_set_role', { repo, login, role })
export const removeCollaborator = (repo, login) =>
  adminCall('github_admin_remove_collaborator', { repo, login })
export const cancelInvitation = (repo, id) =>
  adminCall('github_admin_cancel_invitation', { repo, id })

// Secrets and variables; `scope` is `{ kind: 'actions' | 'dependabot', environment }`.
export const environments = (repo) => adminCall('github_admin_environments', { repo })
export const secrets = (repo, scope) => adminCall('github_admin_secrets', { repo, scope })
export const setSecret = (repo, scope, name, value) =>
  adminCall('github_admin_set_secret', { repo, scope, name, value })
export const deleteSecret = (repo, scope, name) =>
  adminCall('github_admin_delete_secret', { repo, scope, name })
export const variables = (repo, environment) =>
  adminCall('github_admin_variables', { repo, environment })
export const setVariable = (repo, environment, name, value) =>
  adminCall('github_admin_set_variable', { repo, environment, name, value })
export const deleteVariable = (repo, environment, name) =>
  adminCall('github_admin_delete_variable', { repo, environment, name })

// Branch rulesets; `enforcement` 'active', 'evaluate' or 'disabled'.
export const rulesets = (repo) => adminCall('github_admin_rulesets', { repo })
export const ruleset = (repo, id) => adminCall('github_admin_ruleset', { repo, id })
export const setEnforcement = (repo, id, enforcement) =>
  adminCall('github_admin_set_enforcement', { repo, id, enforcement })
export const protectDefault = (repo, requirePullRequest, blockForcePush) =>
  adminCall('github_admin_protect_default', { repo, requirePullRequest, blockForcePush })

// Actions: runs 30 a page from 1, and workflows with their dispatch inputs.
export const runs = (repo, page) => adminCall('github_admin_runs', { repo, page })
export const rerunFailed = (repo, id) => adminCall('github_admin_rerun_failed', { repo, id })
export const cancelRun = (repo, id) => adminCall('github_admin_cancel_run', { repo, id })
export const workflows = (repo) => adminCall('github_admin_workflows', { repo })
export const dispatch = (repo, workflowId, ref, inputs) =>
  adminCall('github_admin_dispatch', { repo, workflowId, ref, inputs })

// Webhooks and their deliveries.
export const hooks = (repo) => adminCall('github_admin_hooks', { repo })
export const addHook = (repo, url, contentType, secret, events) =>
  adminCall('github_admin_add_hook', { repo, url, contentType, secret, events })
export const deleteHook = (repo, id) => adminCall('github_admin_delete_hook', { repo, id })
export const pingHook = (repo, id) => adminCall('github_admin_ping_hook', { repo, id })
export const deliveries = (repo, id) => adminCall('github_admin_deliveries', { repo, id })
export const redeliver = (repo, hookId, deliveryId) =>
  adminCall('github_admin_redeliver', { repo, hookId, deliveryId })

// Deploy keys.
export const deployKeys = (repo) => adminCall('github_admin_deploy_keys', { repo })
export const addDeployKey = (repo, title, key, readOnly) =>
  adminCall('github_admin_add_deploy_key', { repo, title, key, readOnly })
export const deleteDeployKey = (repo, id) =>
  adminCall('github_admin_delete_deploy_key', { repo, id })

// The repository last managed, kept on the device.
const REPO_KEY = 'cortexmd.adminRepo'

export function readAdminRepo(storage = window.localStorage) {
  const stored = readStored(storage, REPO_KEY)
  return typeof stored === 'string' ? stored : null
}

export const writeAdminRepo = (repo, storage = window.localStorage) =>
  writeStored(storage, REPO_KEY, repo)
