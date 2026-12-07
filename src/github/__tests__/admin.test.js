// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  adminRepos,
  collaborators,
  onAdminInfo,
  readAdminRepo,
  removeAdminToken,
  setAdminToken,
  writeAdminRepo,
} from '../admin.js'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const LOCKED = { code: 'POLICY_DENIED', message: 'Unlock to manage repositories.' }
const CANCELLED = { code: 'POLICY_DENIED', message: 'Unlock was cancelled.' }
const SCOPE = { code: 'POLICY_DENIED', message: 'The admin token has no admin access to o/app.' }
const REPOS = [{ name: 'o/app', private: true, description: null }]

const commands = () => invoke.mock.calls.map(([command]) => command)

beforeEach(() => {
  vi.clearAllMocks()
  localStorage.clear()
})

describe('adminCall', () => {
  it('passes the command through while unlocked', async () => {
    invoke.mockResolvedValueOnce(REPOS)
    await expect(adminRepos()).resolves.toEqual(REPOS)
    expect(commands()).toEqual(['github_admin_repos'])
  })

  it('unlocks a locked phone and tries once more', async () => {
    invoke
      .mockRejectedValueOnce(LOCKED)
      .mockResolvedValueOnce({ unlockedUntil: 1_800_000_300 })
      .mockResolvedValueOnce(REPOS)
    await expect(adminRepos()).resolves.toEqual(REPOS)
    expect(commands()).toEqual(['github_admin_repos', 'github_admin_unlock', 'github_admin_repos'])
  })

  it('rejects with the unlock’s message when it’s cancelled, never retrying', async () => {
    invoke.mockRejectedValueOnce(LOCKED).mockRejectedValueOnce(CANCELLED)
    await expect(adminRepos()).rejects.toEqual(CANCELLED)
    expect(commands()).toEqual(['github_admin_repos', 'github_admin_unlock'])
  })

  it('retries only once, rejecting when still locked', async () => {
    invoke
      .mockRejectedValueOnce(LOCKED)
      .mockResolvedValueOnce({ unlockedUntil: 1 })
      .mockRejectedValueOnce(LOCKED)
    await expect(adminRepos()).rejects.toEqual(LOCKED)
    expect(commands()).toEqual(['github_admin_repos', 'github_admin_unlock', 'github_admin_repos'])
  })

  it('leaves other refusals as they are, without unlocking', async () => {
    invoke.mockRejectedValueOnce(SCOPE)
    await expect(collaborators('o/app')).rejects.toEqual(SCOPE)
    expect(commands()).toEqual(['github_admin_collaborators'])
  })

  it('asks to unlock once for commands locked together', async () => {
    let unlock
    invoke.mockImplementation((command) => {
      if (command === 'github_admin_unlock') return new Promise((done) => (unlock = done))
      return invoke.mock.calls.filter(([seen]) => seen === command).length === 1
        ? Promise.reject(LOCKED)
        : Promise.resolve([])
    })
    const both = Promise.all([adminRepos(), collaborators('o/app')])
    await vi.waitFor(() => expect(unlock).toBeDefined())
    unlock({ unlockedUntil: 1 })
    await expect(both).resolves.toEqual([[], []])
    expect(commands().filter((command) => command === 'github_admin_unlock')).toHaveLength(1)
  })
})

describe('the admin token', () => {
  it('tells listeners of a token saved or removed', async () => {
    const heard = vi.fn()
    const stop = onAdminInfo(heard)
    invoke.mockResolvedValueOnce({ token: 'saved', login: null, locked: false })
    await setAdminToken('ghp_x')
    expect(invoke).toHaveBeenCalledWith('github_set_admin_token', { token: 'ghp_x' })
    expect(heard).toHaveBeenLastCalledWith({ token: 'saved', login: null, locked: false })
    stop()
    invoke.mockResolvedValueOnce({ token: 'none', login: null, locked: false })
    await removeAdminToken()
    expect(heard).toHaveBeenCalledOnce()
  })
})

describe('the repository managed', () => {
  it('is kept on the device, and null when none or unreadable', () => {
    expect(readAdminRepo()).toBeNull()
    writeAdminRepo('o/app')
    expect(readAdminRepo()).toBe('o/app')
    localStorage.setItem('cortexmd.adminRepo', '{"x": 1}')
    expect(readAdminRepo()).toBeNull()
  })
})
