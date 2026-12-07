// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  githubInfo,
  githubStatus,
  refreshGitHub,
  removeGitHubToken,
  setGitHubRepos,
  setGitHubToken,
} from '../github.js'
import { GitHubSettings } from '../GitHubSettings.jsx'

vi.mock('../github.js', async (actual) => ({
  ...(await actual()),
  githubInfo: vi.fn(),
  githubStatus: vi.fn(),
  refreshGitHub: vi.fn(),
  removeGitHubToken: vi.fn(),
  setGitHubRepos: vi.fn(),
  setGitHubToken: vi.fn(),
  onGitHubStatus: vi.fn(async () => () => {}),
  onGitHubChanged: vi.fn(async () => () => {}),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const TOKEN = 'ghp_0123456789abcdefghijklmnopqrstuvwxyzAB'
const NONE = { token: 'none', repos: [], agentRepos: [] }
const SAVED = { token: 'saved', repos: ['o/r'], agentRepos: [] }
const IDLE = { refreshing: false, lastRefreshed: null, problem: null, statusMoves: false }

let root, container

async function mount(info, status = IDLE) {
  githubInfo.mockResolvedValue(info)
  githubStatus.mockResolvedValue(status)
  await act(async () => root.render(<GitHubSettings />))
}

beforeEach(() => {
  vi.clearAllMocks()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)
const tokenField = () => container.querySelector('input[type="password"]')
const type = (element, value) =>
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(element, value)
    element.dispatchEvent(new Event('input', { bubbles: true }))
  })
const click = (element) =>
  act(async () => {
    element.click()
  })
const note = () => container.querySelector('[aria-live]').textContent

describe('GitHubSettings', () => {
  it('saves a typed token masked, then never shows it again', async () => {
    await mount(NONE)
    expect(container.querySelector('h2').textContent).toBe('GitHub')
    expect(button('Refresh now').disabled).toBe(true)
    type(tokenField(), TOKEN)
    setGitHubToken.mockResolvedValue({ ...NONE, token: 'saved' })
    await click(button('Save'))
    expect(setGitHubToken).toHaveBeenCalledWith(TOKEN)
    expect(tokenField()).toBeNull()
    expect(container.textContent).toContain('Token saved')
    expect(container.innerHTML).not.toContain(TOKEN)
    expect(button('Replace')).toBeDefined()
  })

  it('keeps the field empty when GitHub’s token shape is refused, saying why', async () => {
    await mount(NONE)
    type(tokenField(), 'not a token')
    setGitHubToken.mockRejectedValue({
      code: 'PATH_INVALID',
      message: 'That doesn’t look like a GitHub token.',
    })
    await click(button('Save'))
    expect(note()).toBe('That doesn’t look like a GitHub token.')
    expect(tokenField().value).toBe('')
  })

  it('replaces or removes a saved token', async () => {
    await mount(SAVED)
    await click(button('Replace'))
    expect(tokenField().value).toBe('')
    await click(button('Cancel'))
    expect(tokenField()).toBeNull()
    removeGitHubToken.mockResolvedValue({ ...SAVED, token: 'none' })
    await click(button('Remove'))
    expect(removeGitHubToken).toHaveBeenCalled()
    expect(tokenField()).not.toBeNull()
  })

  it('adds and removes repositories to bring in', async () => {
    await mount(SAVED)
    const [repoField] = container.querySelectorAll('input[placeholder="owner/name"]')
    type(repoField, ' o/other ')
    setGitHubRepos.mockResolvedValue({ ...SAVED, repos: ['o/r', 'o/other'] })
    await click(container.querySelectorAll('button[type="submit"]')[0])
    expect(setGitHubRepos).toHaveBeenCalledWith(['o/r', 'o/other'], false)
    expect(repoField.value).toBe('')
    setGitHubRepos.mockResolvedValue(SAVED)
    await click(container.querySelector('[aria-label="Remove o/other"]'))
    expect(setGitHubRepos).toHaveBeenLastCalledWith(['o/r'], false)
  })

  it('refreshes now and words a missing scope plainly', async () => {
    await mount(SAVED)
    refreshGitHub.mockResolvedValue({
      ...IDLE,
      lastRefreshed: 1_800_000_000,
      problem: { kind: 'missingScope', repo: 'o/r' },
    })
    await click(button('Refresh now'))
    expect(container.querySelector('[role="status"]').textContent).toMatch(/^Last refreshed/)
    expect(container.querySelector('[data-testid="github-problem"]').textContent).toContain(
      'repo and project scopes',
    )
  })

  it('says when GitHub can’t be reached or refuses the token', async () => {
    await mount(SAVED, { ...IDLE, problem: { kind: 'offline' } })
    expect(container.textContent).toContain('GitHub can’t be reached')
    act(() => root.unmount())
    root = createRoot(container)
    await mount(SAVED, { ...IDLE, problem: { kind: 'badToken' } })
    expect(container.textContent).toContain('GitHub refused this token')
  })
})
