// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  githubAvailableRepos,
  githubInfo,
  githubStatus,
  refreshGitHub,
  removeGitHubToken,
  setGitHubRepos,
  setGitHubToken,
} from '../github.js'
import { GitHubSettings } from '../GitHubSettings.jsx'
import { githubAdminInfo, removeAdminToken, setAdminToken } from '../admin.js'

vi.mock('../admin.js', async (actual) => ({
  ...(await actual()),
  githubAdminInfo: vi.fn(),
  removeAdminToken: vi.fn(),
  setAdminToken: vi.fn(),
}))

vi.mock('../github.js', async (actual) => ({
  ...(await actual()),
  githubAvailableRepos: vi.fn(),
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
// jsdom doesn't lay out, so there's nothing to scroll.
Element.prototype.scrollIntoView = () => {}

const TOKEN = 'ghp_0123456789abcdefghijklmnopqrstuvwxyzAB'
const NONE = { token: 'none', repos: [], agentRepos: [] }
const SAVED = { token: 'saved', repos: ['o/r'], agentRepos: [] }
const IDLE = { refreshing: false, lastRefreshed: null, problem: null, statusMoves: false }

const ADMIN_TOKEN = 'ghp_admin56789abcdefghijklmnopqrstuvwxyzAB'
const NO_ADMIN = { token: 'none', login: null, locked: false }

let root, container, onManage

async function mount(info, status = IDLE, admin = NO_ADMIN) {
  githubInfo.mockResolvedValue(info)
  githubStatus.mockResolvedValue(status)
  githubAdminInfo.mockResolvedValue(admin)
  onManage = vi.fn()
  await act(async () => root.render(<GitHubSettings onManage={onManage} />))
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
// The admin token's part, after the work token's.
const adminPart = () => container.querySelector('h3').parentElement
const tokenField = () =>
  [...container.querySelectorAll('input[type="password"]')].find(
    (input) => !adminPart().contains(input),
  ) ?? null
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
// The first picker: repositories to bring in.
const picker = () => container.querySelector('[role="combobox"]')
const options = () => [...container.querySelectorAll('[role="option"]')]
const optionTexts = () => options().map((option) => option.textContent)
const listNotice = () => container.querySelector('[role="listbox"] + [role="status"]').textContent
const focus = (element) =>
  act(async () => {
    element.focus()
  })
const key = (element, name) =>
  act(async () => {
    element.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true }))
  })
// What the token reaches; `o/r` is already brought in.
const REACHED = [
  { name: 'o/r', private: false, description: null },
  { name: 'o/app', private: true, description: 'The desktop app' },
  { name: 'team/site', private: false, description: null },
]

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

  it('lists the token’s repositories on focus, leaving out those added, and adds one clicked', async () => {
    githubAvailableRepos.mockResolvedValue({ repos: REACHED, more: false, problem: null })
    await mount(SAVED)
    await focus(picker())
    expect(githubAvailableRepos).toHaveBeenCalledOnce()
    expect(picker().getAttribute('aria-expanded')).toBe('true')
    expect(optionTexts()).toEqual(['o/appPrivateThe desktop app', 'team/site'])
    setGitHubRepos.mockResolvedValue({ ...SAVED, repos: ['o/r', 'team/site'] })
    await click(options()[1])
    expect(setGitHubRepos).toHaveBeenCalledWith(['o/r', 'team/site'], false)
    // Focusing again reads nothing new from GitHub.
    await focus(picker())
    expect(githubAvailableRepos).toHaveBeenCalledOnce()
  })

  it('narrows by name or description as typed, and picks with the arrows and Enter', async () => {
    githubAvailableRepos.mockResolvedValue({ repos: REACHED, more: false, problem: null })
    await mount(SAVED)
    await focus(picker())
    type(picker(), 'desktop')
    expect(optionTexts()).toEqual(['o/appPrivateThe desktop app'])
    type(picker(), 'S')
    expect(optionTexts()).toEqual(['o/appPrivateThe desktop app', 'team/site'])
    await key(picker(), 'ArrowDown')
    expect(picker().getAttribute('aria-activedescendant')).toBe(options()[1].id)
    setGitHubRepos.mockResolvedValue(SAVED)
    await key(picker(), 'Enter')
    expect(setGitHubRepos).toHaveBeenCalledWith(['o/r', 'team/site'], false)
    expect(picker().value).toBe('')
  })

  it('offers a typed owner/name it doesn’t list, and none when nothing matches', async () => {
    githubAvailableRepos.mockResolvedValue({ repos: REACHED, more: false, problem: null })
    await mount(SAVED)
    await focus(picker())
    type(picker(), 'zzz')
    expect(options()).toEqual([])
    expect(listNotice()).toBe('No repositories match. Type owner/name to add one.')
    type(picker(), 'other/lib')
    expect(optionTexts()).toEqual(['Add other/libNot in your list; GitHub checks it on refresh'])
    setGitHubRepos.mockResolvedValue(SAVED)
    await key(picker(), 'Enter')
    expect(setGitHubRepos).toHaveBeenCalledWith(['o/r', 'other/lib'], false)
  })

  it('says why none are listed without a token, and asks again once one is saved', async () => {
    githubAvailableRepos.mockResolvedValue({ repos: [], more: false, problem: { kind: 'noToken' } })
    await mount(NONE)
    await focus(picker())
    expect(listNotice()).toBe(
      'Save a token above to pick from your repositories, or type owner/name.',
    )
    act(() => picker().blur())
    type(tokenField(), TOKEN)
    setGitHubToken.mockResolvedValue({ ...NONE, token: 'saved' })
    await click(button('Save'))
    githubAvailableRepos.mockResolvedValue({ repos: REACHED, more: true, problem: null })
    await focus(picker())
    expect(githubAvailableRepos).toHaveBeenCalledTimes(2)
    expect(listNotice()).toBe('Showing the 500 you pushed to last. Type owner/name for others.')
  })

  it('closes the list on Escape and removes a repository from its pill', async () => {
    githubAvailableRepos.mockResolvedValue({ repos: REACHED, more: false, problem: null })
    await mount(SAVED)
    await focus(picker())
    await key(picker(), 'Escape')
    expect(picker().getAttribute('aria-expanded')).toBe('false')
    setGitHubRepos.mockResolvedValue({ ...SAVED, repos: [] })
    await click(container.querySelector('[aria-label="Remove o/r"]'))
    expect(setGitHubRepos).toHaveBeenLastCalledWith([], false)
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

  describe('the admin token', () => {
    const adminField = () => adminPart().querySelector('input[type="password"]')
    const adminSave = () =>
      [...adminPart().querySelectorAll('button')].find((each) => each.textContent === 'Save')
    const adminNote = () => adminPart().querySelector('[aria-live]').textContent

    it('says what it’s for and its scopes, with no Manage repositories until saved', async () => {
      await mount(SAVED)
      expect(container.querySelector('h3').textContent).toBe('Admin token')
      expect(container.textContent).toContain('repo scope, plus admin:repo_hook for webhooks')
      expect(button('Manage repositories')).toBeUndefined()
    })

    it('saves it masked, naming the login GitHub confirmed, then offers Manage repositories', async () => {
      await mount(SAVED)
      type(adminField(), ADMIN_TOKEN)
      setAdminToken.mockResolvedValue({ token: 'saved', login: 'octo', locked: false })
      await click(adminSave())
      expect(setAdminToken).toHaveBeenCalledWith(ADMIN_TOKEN)
      expect(setGitHubToken).not.toHaveBeenCalled()
      expect(adminField()).toBeNull()
      expect(container.textContent).toContain('Admin token saved for octo')
      expect(container.innerHTML).not.toContain(ADMIN_TOKEN)
      await click(button('Manage repositories'))
      expect(onManage).toHaveBeenCalledOnce()
    })

    it('clears the field when refused, as for the work token’s value, saying why', async () => {
      await mount(SAVED)
      type(adminField(), TOKEN)
      setAdminToken.mockRejectedValue({
        code: 'PATH_INVALID',
        message: 'That’s the work token. Use a separate admin token.',
      })
      await click(adminSave())
      expect(adminNote()).toBe('That’s the work token. Use a separate admin token.')
      expect(adminField().value).toBe('')
      expect(button('Manage repositories')).toBeUndefined()
    })

    it('removes it, taking Manage repositories away', async () => {
      await mount(NONE, IDLE, { token: 'saved', login: null, locked: false })
      expect(container.textContent).toContain('Admin token saved')
      removeAdminToken.mockResolvedValue(NO_ADMIN)
      await click(
        [...adminPart().querySelectorAll('button')].find((each) => each.textContent === 'Remove'),
      )
      expect(removeAdminToken).toHaveBeenCalled()
      expect(removeGitHubToken).not.toHaveBeenCalled()
      expect(button('Manage repositories')).toBeUndefined()
      expect(adminField()).not.toBeNull()
    })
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
