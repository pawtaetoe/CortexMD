// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setAdminToken } from '../../admin.js'
import { useAdminTokenSet } from '../../useGitHub.js'
import { AdminView } from '../AdminView.jsx'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
Element.prototype.scrollIntoView = () => {}

const REPO = 'o/app'
const LOCKED = { code: 'POLICY_DENIED', message: 'Unlock to manage repositories.' }
const SETTINGS = {
  description: 'The app',
  topics: ['notes'],
  visibility: 'private',
  defaultBranch: 'main',
  branches: ['main', 'dev'],
  hasIssues: true,
  hasWiki: false,
  hasProjects: false,
  hasDiscussions: false,
  allowMergeCommit: true,
  allowSquashMerge: true,
  allowRebaseMerge: false,
  deleteBranchOnMerge: false,
  archived: false,
}
// What each read answers unless a test says otherwise: nothing yet, everywhere.
const EMPTY = {
  github_admin_repos: [
    { name: REPO, private: true, description: 'The app' },
    { name: 'o/site', private: false, description: null },
  ],
  github_admin_repo_settings: SETTINGS,
  github_admin_collaborators: [],
  github_admin_invitations: [],
  github_admin_environments: [],
  github_admin_secrets: [],
  github_admin_variables: [],
  github_admin_rulesets: [],
  github_admin_runs: { runs: [], more: false },
  github_admin_workflows: [],
  github_admin_hooks: [],
  github_admin_deploy_keys: [],
  peers_list: { peers: [], kept: 'device' },
}

let root, container, answers, props

// Answers each command from `answers`: a value, a function of the args, or `{ reject }`.
function answer(command, args) {
  const found = command in answers ? answers[command] : null
  if (typeof found === 'function') return found(args)
  if (found?.reject) return Promise.reject(found.reject)
  return Promise.resolve(found)
}

async function mount(extra = {}) {
  props = { tokenSet: true, repo: REPO, onRepo: vi.fn(), onSettings: vi.fn(), ...extra }
  await act(async () => root.render(<AdminView {...props} />))
}

beforeEach(() => {
  vi.clearAllMocks()
  answers = { ...EMPTY }
  invoke.mockImplementation(answer)
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const section = (title) =>
  [...container.querySelectorAll('section')].find((each) =>
    each.querySelector('h2').textContent.endsWith(title),
  )
const buttonIn = (scope, name) =>
  [...scope.querySelectorAll('button')].find((each) => each.textContent === name)
const click = (element) =>
  act(async () => {
    element.click()
  })
const setValue = (element, value) =>
  act(async () => {
    const proto = Object.getPrototypeOf(element)
    Object.getOwnPropertyDescriptor(proto, 'value').set.call(element, value)
    element.dispatchEvent(
      new Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }),
    )
  })
const submit = (form) =>
  act(async () => form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
const sheet = () => container.querySelector('[role="alertdialog"]')
const confirmSheet = () => submit(sheet())
const calledWith = (command) => invoke.mock.calls.filter(([name]) => name === command)

describe('AdminView, entering', () => {
  it('only points to Settings without an admin token, reading nothing', async () => {
    await mount({ tokenSet: false })
    expect(container.textContent).toContain('Add an admin token in Settings → GitHub')
    expect(invoke).not.toHaveBeenCalled()
    await click(buttonIn(container, 'Open Settings'))
    expect(props.onSettings).toHaveBeenCalled()
  })

  it('asks for a repository when none was managed yet, offering those administered', async () => {
    await mount({ repo: null })
    expect(container.querySelectorAll('section')).toHaveLength(0)
    const picker = container.querySelector('[role="combobox"]')
    await act(async () => picker.focus())
    const options = [...container.querySelectorAll('[role="option"]')]
    expect(options.map((option) => option.textContent)).toEqual(['o/appPrivateThe app', 'o/site'])
    await click(options[1])
    expect(props.onRepo).toHaveBeenCalledWith('o/site')
  })

  it('shows every area in order for the repository managed', async () => {
    await mount()
    expect(
      [...container.querySelectorAll('section h2')].map((heading) => heading.textContent.slice(1)),
    ).toEqual([
      'Settings',
      'Collaborators',
      'Secrets & variables',
      'Branch rulesets',
      'Actions',
      'Webhooks',
      'Deploy keys',
    ])
  })

  it('folds an area from its heading, at once', async () => {
    await mount()
    const toggle = section('Webhooks').querySelector('h2 button')
    await click(toggle)
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(document.getElementById(toggle.getAttribute('aria-controls')).hidden).toBe(true)
  })

  it('unlocks a locked phone once, then reads everything', async () => {
    const locked = new Set(Object.keys(EMPTY))
    invoke.mockImplementation((command, args) => {
      if (command === 'github_admin_unlock') return Promise.resolve({ unlockedUntil: 1 })
      if (locked.delete(command)) return Promise.reject(LOCKED)
      return answer(command, args)
    })
    await mount()
    expect(calledWith('github_admin_unlock')).toHaveLength(1)
    expect(section('Deploy keys').textContent).toContain('No deploy keys yet.')
  })

  it('says when unlocking was cancelled, with Retry', async () => {
    invoke.mockImplementation((command) =>
      command === 'github_admin_unlock'
        ? Promise.reject({ code: 'POLICY_DENIED', message: 'Unlock was cancelled.' })
        : Promise.reject(LOCKED),
    )
    await mount()
    expect(section('Collaborators').querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t read the collaborators. Unlock was cancelled.',
    )
    invoke.mockImplementation(answer)
    await click(buttonIn(section('Collaborators'), 'Retry'))
    expect(section('Collaborators').textContent).toContain('Only you have access.')
  })
})

// Each area's read: what it calls, what it says with nothing, and what it calls the error.
const AREAS = [
  ['Collaborators', 'github_admin_collaborators', 'Only you have access.', 'the collaborators'],
  ['Secrets & variables', 'github_admin_secrets', 'No secrets in o/app yet.', 'the secrets'],
  ['Branch rulesets', 'github_admin_rulesets', 'No rulesets yet.', 'the rulesets'],
  ['Actions', 'github_admin_runs', 'No workflow runs yet.', 'the workflow runs'],
  ['Webhooks', 'github_admin_hooks', 'No webhooks yet.', 'the webhooks'],
  ['Deploy keys', 'github_admin_deploy_keys', 'No deploy keys yet.', 'the deploy keys'],
]

describe.each(AREAS)('AdminView, %s', (title, command, empty, what) => {
  it('shows a skeleton while reading, then says there is nothing', async () => {
    let done
    answers[command] = () => new Promise((resolve) => (done = resolve))
    await mount()
    expect(section(title).querySelector('[data-testid="admin-skeleton"]')).not.toBeNull()
    expect(section(title).textContent).not.toContain(empty)
    await act(async () => done(EMPTY[command]))
    expect(section(title).querySelector('[data-testid="admin-skeleton"]')).toBeNull()
    expect(section(title).textContent).toContain(empty)
  })

  it('shows the plain error with Retry, then the list once it reads', async () => {
    const scope = {
      code: 'POLICY_DENIED',
      message: 'This needs the admin token’s admin:repo_hook scope.',
    }
    answers[command] = { reject: scope }
    await mount()
    expect(section(title).querySelector('[role="alert"]').textContent).toContain(
      `Couldn’t read ${what}. ${scope.message}`,
    )
    answers[command] = EMPTY[command]
    await click(buttonIn(section(title), 'Retry'))
    expect(section(title).querySelector('[role="alert"]')).toBeNull()
    expect(section(title).textContent).toContain(empty)
  })
})

describe('AdminView, Settings', () => {
  it('shows the error with Retry when the settings can’t be read', async () => {
    answers.github_admin_repo_settings = {
      reject: { code: 'INTERNAL', message: 'GitHub can’t be reached. Nothing was changed.' },
    }
    await mount()
    expect(section('Settings').querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t read the settings. GitHub can’t be reached.',
    )
    answers.github_admin_repo_settings = SETTINGS
    await click(buttonIn(section('Settings'), 'Retry'))
    expect(section('Settings').querySelector('select').value).toBe('main')
  })

  it('saves a feature as it’s ticked', async () => {
    answers.github_admin_update_repo = ({ changes }) => Promise.resolve({ ...SETTINGS, ...changes })
    await mount()
    const wiki = [...section('Settings').querySelectorAll('label')].find(
      (label) => label.textContent === 'Wiki',
    )
    await click(wiki.querySelector('input'))
    expect(invoke).toHaveBeenCalledWith('github_admin_update_repo', {
      repo: REPO,
      changes: { hasWiki: true },
    })
    expect(wiki.querySelector('input').checked).toBe(true)
  })

  it('makes the repository public only once its name is typed in the sheet', async () => {
    answers.github_admin_update_repo = ({ changes }) => Promise.resolve({ ...SETTINGS, ...changes })
    await mount()
    await click(buttonIn(section('Settings'), 'Make public…'))
    expect(sheet().querySelector('h2').textContent).toBe('Make o/app public?')
    await confirmSheet()
    expect(calledWith('github_admin_update_repo')).toHaveLength(0)
    await setValue(sheet().querySelector('input'), REPO)
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_update_repo', {
      repo: REPO,
      changes: { visibility: 'public' },
    })
    expect(sheet()).toBeNull()
    expect(buttonIn(section('Settings'), 'Make private…')).toBeDefined()
  })

  it('archives after confirming, naming the repository', async () => {
    answers.github_admin_archive = null
    await mount()
    await click(buttonIn(section('Settings'), 'Archive…'))
    expect(sheet().querySelector('h2').textContent).toBe('Archive o/app?')
    answers.github_admin_repo_settings = { ...SETTINGS, archived: true }
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_archive', { repo: REPO })
    expect(section('Settings').textContent).toContain('This repository is archived')
  })
})

describe('AdminView, writes', () => {
  it('removes a collaborator only after the sheet, then reads them again', async () => {
    answers.github_admin_collaborators = [{ login: 'alice', role: 'write' }]
    await mount()
    await click(buttonIn(section('Collaborators'), 'Remove…'))
    expect(sheet().querySelector('h2').textContent).toBe('Remove alice from o/app?')
    expect(calledWith('github_admin_remove_collaborator')).toHaveLength(0)
    answers.github_admin_collaborators = []
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_remove_collaborator', {
      repo: REPO,
      login: 'alice',
    })
    expect(section('Collaborators').textContent).toContain('Only you have access.')
  })

  it('invites someone with the role picked', async () => {
    await mount()
    const area = section('Collaborators')
    await setValue(area.querySelector('#o\\/app-invite'), 'bob')
    await setValue(area.querySelector('select[aria-label="Role to invite with"]'), 'triage')
    await submit(area.querySelector('#o\\/app-invite').form)
    expect(invoke).toHaveBeenCalledWith('github_admin_invite', {
      repo: REPO,
      login: 'bob',
      role: 'triage',
    })
  })

  it('picks a peer to invite, and offers Peers for a username typed by hand', async () => {
    answers.peers_list = {
      peers: [{ id: '1', name: 'Kim', email: 'k@example.com', user: null, githubLogin: 'kim' }],
      kept: 'device',
    }
    await mount()
    const area = section('Collaborators')
    await click(buttonIn(area, 'Kim@kim'))
    expect(area.querySelector('#o\\/app-invite').value).toBe('kim')
    await submit(area.querySelector('#o\\/app-invite').form)
    expect(area.textContent).not.toContain('Keep @kim')
    await setValue(area.querySelector('#o\\/app-invite'), 'lee')
    await submit(area.querySelector('#o\\/app-invite').form)
    expect(area.textContent).toContain('Keep @lee in your Peers to pick next time?')
  })

  it('sends a secret once, clearing its value from the page', async () => {
    const value = 'hunter2-very-secret'
    await mount()
    const area = section('Secrets & variables')
    const field = () => area.querySelector('input[aria-label="Secret value"]')
    expect(field().type).toBe('password')
    await setValue(area.querySelector('input[aria-label="Secret name"]'), 'deploy_token')
    await setValue(field(), value)
    answers.github_admin_secrets = [{ name: 'DEPLOY_TOKEN', updatedAt: '2026-12-08T10:00:00Z' }]
    await submit(field().form)
    expect(invoke).toHaveBeenCalledWith('github_admin_set_secret', {
      repo: REPO,
      scope: { kind: 'actions', environment: null },
      name: 'DEPLOY_TOKEN',
      value,
    })
    expect(field().value).toBe('')
    expect(container.innerHTML).not.toContain(value)
    expect(area.querySelector('[aria-label="Secrets"]').textContent).toContain('DEPLOY_TOKEN')
  })

  it('clears a secret’s value even when GitHub refuses it', async () => {
    const value = 'hunter2-very-secret'
    answers.github_admin_set_secret = {
      reject: { code: 'PATH_INVALID', message: 'The name is not allowed.' },
    }
    await mount()
    const area = section('Secrets & variables')
    const field = area.querySelector('input[aria-label="Secret value"]')
    await setValue(area.querySelector('input[aria-label="Secret name"]'), 'GITHUB_X')
    await setValue(field, value)
    await submit(field.form)
    expect(field.value).toBe('')
    expect(container.innerHTML).not.toContain(value)
    expect(area.textContent).toContain('The name is not allowed.')
  })

  it('deletes a Dependabot secret only after the sheet', async () => {
    answers.github_admin_secrets = ({ scope }) =>
      Promise.resolve(scope.kind === 'dependabot' ? [{ name: 'NPM', updatedAt: null }] : [])
    await mount()
    const area = section('Secrets & variables')
    await click(area.querySelector('[role="radio"][aria-label="Dependabot"]'))
    expect(area.querySelector('[aria-label="Variables"]')).toBeNull()
    await click(buttonIn(area, 'Delete…'))
    expect(sheet().querySelector('h2').textContent).toBe('Delete the secret NPM?')
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_delete_secret', {
      repo: REPO,
      scope: { kind: 'dependabot', environment: null },
      name: 'NPM',
    })
  })

  it('reads an environment’s secrets and variables when it’s picked', async () => {
    answers.github_admin_environments = ['production']
    await mount()
    const area = section('Secrets & variables')
    await setValue(area.querySelector('select[aria-label="Where"]'), 'production')
    expect(invoke).toHaveBeenCalledWith('github_admin_secrets', {
      repo: REPO,
      scope: { kind: 'actions', environment: 'production' },
    })
    expect(invoke).toHaveBeenCalledWith('github_admin_variables', {
      repo: REPO,
      environment: 'production',
    })
    expect(area.textContent).toContain('No secrets in the production environment yet.')
  })

  it('disables a ruleset only after the sheet; other changes go at once', async () => {
    answers.github_admin_rulesets = [
      { id: 7, name: 'Main', target: 'branch', enforcement: 'active' },
    ]
    await mount()
    const enforcement = () => section('Branch rulesets').querySelector('select')
    await setValue(enforcement(), 'evaluate')
    expect(invoke).toHaveBeenCalledWith('github_admin_set_enforcement', {
      repo: REPO,
      id: 7,
      enforcement: 'evaluate',
    })
    await setValue(enforcement(), 'disabled')
    expect(sheet().querySelector('h2').textContent).toBe('Disable the ruleset Main?')
    expect(calledWith('github_admin_set_enforcement')).toHaveLength(1)
    await confirmSheet()
    expect(invoke).toHaveBeenLastCalledWith('github_admin_set_enforcement', {
      repo: REPO,
      id: 7,
      enforcement: 'disabled',
    })
    expect(enforcement().value).toBe('disabled')
  })

  it('shows a ruleset’s rules, and protects the default branch from the template', async () => {
    answers.github_admin_rulesets = [
      { id: 7, name: 'Main', target: 'branch', enforcement: 'active' },
    ]
    answers.github_admin_ruleset = {
      id: 7,
      name: 'Main',
      target: 'branch',
      enforcement: 'active',
      conditions: {},
      rules: [{ type: 'non_fast_forward' }],
    }
    answers.github_admin_protect_default = { id: 8 }
    await mount()
    const area = section('Branch rulesets')
    await click(buttonIn(area, 'View rules'))
    expect(invoke).toHaveBeenCalledWith('github_admin_ruleset', { repo: REPO, id: 7 })
    expect(area.querySelector('[aria-label="Rules of Main"]').textContent).toBe('non fast forward')
    await click(buttonIn(area, 'Add ruleset'))
    expect(invoke).toHaveBeenCalledWith('github_admin_protect_default', {
      repo: REPO,
      requirePullRequest: true,
      blockForcePush: true,
    })
  })

  it('re-runs a failed run and cancels one running', async () => {
    answers.github_admin_runs = {
      runs: [
        {
          id: 1,
          name: 'CI',
          branch: 'main',
          event: 'push',
          status: 'completed',
          conclusion: 'failure',
          createdAt: '2026-12-08T10:00:00Z',
          url: '',
        },
        {
          id: 2,
          name: 'Deploy',
          branch: 'main',
          event: 'push',
          status: 'in_progress',
          conclusion: null,
          createdAt: '2026-12-08T11:00:00Z',
          url: '',
        },
      ],
      more: false,
    }
    await mount()
    const area = section('Actions')
    expect(area.textContent).toContain('Failed')
    expect(area.textContent).toContain('In progress')
    await click(buttonIn(area, 'Re-run failed'))
    expect(invoke).toHaveBeenCalledWith('github_admin_rerun_failed', { repo: REPO, id: 1 })
    await click(buttonIn(area, 'Cancel'))
    expect(invoke).toHaveBeenCalledWith('github_admin_cancel_run', { repo: REPO, id: 2 })
  })

  it('runs a workflow with a form built from its inputs', async () => {
    answers.github_admin_workflows = [
      {
        id: 3,
        name: 'Build',
        path: '.github/workflows/build.yml',
        dispatchable: false,
        inputs: [],
      },
      {
        id: 4,
        name: 'Release',
        path: '.github/workflows/release.yml',
        dispatchable: true,
        inputs: [
          {
            name: 'channel',
            description: 'Channel',
            required: true,
            default: null,
            type: 'choice',
            options: ['beta', 'stable'],
          },
          {
            name: 'dry',
            description: 'Dry run',
            required: false,
            default: 'true',
            type: 'boolean',
            options: null,
          },
          {
            name: 'notes',
            description: 'Notes',
            required: true,
            default: null,
            type: 'string',
            options: null,
          },
        ],
      },
    ]
    await mount()
    const area = section('Actions')
    expect(
      [...area.querySelectorAll('select[aria-label="Workflow"] option')].map((o) => o.textContent),
    ).toEqual(['Release'])
    const run = () => buttonIn(area, 'Run workflow')
    await setValue(area.querySelector('input[placeholder="main"]'), 'main')
    expect(run().disabled).toBe(true)
    const labelled = (text) =>
      [...area.querySelectorAll('label')].find((label) => label.textContent.startsWith(text))
    await setValue(labelled('Notes').querySelector('input'), 'First cut')
    await setValue(labelled('Channel').querySelector('select'), 'stable')
    await click(labelled('Dry run').querySelector('input'))
    await click(run())
    expect(invoke).toHaveBeenCalledWith('github_admin_dispatch', {
      repo: REPO,
      workflowId: 4,
      ref: 'main',
      inputs: { channel: 'stable', dry: 'false', notes: 'First cut' },
    })
  })

  it('pings a webhook and redelivers one of its deliveries', async () => {
    answers.github_admin_hooks = [
      {
        id: 5,
        url: 'https://example.com/hook',
        events: ['push'],
        active: true,
        contentType: 'json',
        lastStatus: 200,
      },
    ]
    answers.github_admin_deliveries = [
      {
        id: 9,
        event: 'push',
        statusCode: 500,
        deliveredAt: '2026-12-08T10:00:00Z',
        redelivery: false,
      },
    ]
    await mount()
    const area = section('Webhooks')
    await click(buttonIn(area, 'Ping'))
    expect(invoke).toHaveBeenCalledWith('github_admin_ping_hook', { repo: REPO, id: 5 })
    await click(buttonIn(area, 'Deliveries'))
    await click(buttonIn(area, 'Redeliver'))
    expect(invoke).toHaveBeenCalledWith('github_admin_redeliver', {
      repo: REPO,
      hookId: 5,
      deliveryId: 9,
    })
  })

  it('deletes a webhook only after the sheet, naming one GitHub gives no URL', async () => {
    answers.github_admin_hooks = [
      { id: 5, url: null, events: ['push'], active: true, contentType: null, lastStatus: null },
    ]
    await mount()
    const area = section('Webhooks')
    expect(area.textContent).toContain('webhook 5')
    await click(buttonIn(area, 'Delete…'))
    expect(sheet().querySelector('h2').textContent).toBe('Delete the webhook to webhook 5?')
    expect(calledWith('github_admin_delete_hook')).toHaveLength(0)
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_delete_hook', { repo: REPO, id: 5 })
  })

  it('deletes a variable only after the sheet', async () => {
    answers.github_admin_variables = [
      { name: 'REGION', value: 'eu', updatedAt: '2026-12-08T10:00:00Z' },
    ]
    await mount()
    const area = section('Secrets & variables')
    await click(buttonIn(area.querySelector('[aria-label="Variables"]'), 'Delete…'))
    expect(sheet().querySelector('h2').textContent).toBe('Delete the variable REGION?')
    expect(calledWith('github_admin_delete_variable')).toHaveLength(0)
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_delete_variable', {
      repo: REPO,
      environment: null,
      name: 'REGION',
    })
  })

  it('shows what GitHub leaves out or names its own way plainly', async () => {
    answers.github_admin_repo_settings = { ...SETTINGS, visibility: 'internal', description: null }
    answers.github_admin_collaborators = [{ login: 'kim', role: 'security-reviewer' }]
    answers.github_admin_invitations = [
      { id: 3, login: null, role: 'read', createdAt: '2026-12-08T10:00:00Z' },
    ]
    answers.github_admin_runs = {
      runs: [
        {
          id: 1,
          name: null,
          branch: null,
          event: 'schedule',
          status: 'completed',
          conclusion: 'success',
          createdAt: '2026-12-08T10:00:00Z',
          url: '',
        },
      ],
      more: false,
    }
    await mount()
    expect(section('Settings').textContent).toContain('Internal')
    expect(buttonIn(section('Settings'), 'Make private…')).toBeDefined()
    const role = section('Collaborators').querySelector('select[aria-label="Role of kim"]')
    expect(role.value).toBe('security-reviewer')
    expect(section('Collaborators').textContent).toContain('An email invitation')
    expect(section('Actions').textContent).toContain('Run 1')
    expect(section('Actions').textContent).not.toContain('null')
  })

  it('adds a webhook, its secret cleared once sent', async () => {
    answers.github_admin_add_hook = { id: 6 }
    await mount()
    const area = section('Webhooks')
    await setValue(area.querySelector('input[aria-label="Payload URL"]'), 'https://example.com/x')
    await setValue(area.querySelector('input[aria-label="Secret (optional)"]'), 'shh-hook')
    await setValue(
      area.querySelector('input[aria-label="Events, separated by commas"]'),
      'push, release',
    )
    await click(buttonIn(area, 'Add webhook'))
    expect(invoke).toHaveBeenCalledWith('github_admin_add_hook', {
      repo: REPO,
      url: 'https://example.com/x',
      contentType: 'json',
      secret: 'shh-hook',
      events: ['push', 'release'],
    })
    expect(container.innerHTML).not.toContain('shh-hook')
  })

  it('deletes a deploy key only after the sheet, and adds one read-only by default', async () => {
    answers.github_admin_deploy_keys = [
      { id: 11, title: 'CI box', readOnly: true, createdAt: '2026-12-08T10:00:00Z' },
    ]
    answers.github_admin_add_deploy_key = { id: 12 }
    await mount()
    const area = section('Deploy keys')
    await click(buttonIn(area, 'Delete…'))
    expect(sheet().querySelector('h2').textContent).toBe('Delete the deploy key “CI box”?')
    await act(async () =>
      sheet().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })),
    )
    expect(sheet()).toBeNull()
    expect(calledWith('github_admin_delete_deploy_key')).toHaveLength(0)
    await click(buttonIn(area, 'Delete…'))
    await confirmSheet()
    expect(invoke).toHaveBeenCalledWith('github_admin_delete_deploy_key', { repo: REPO, id: 11 })
    await setValue(area.querySelector('input[aria-label="Key title"]'), 'Laptop')
    await setValue(area.querySelector('textarea'), 'ssh-ed25519 AAAAkey')
    await click(buttonIn(area, 'Add key'))
    expect(invoke).toHaveBeenCalledWith('github_admin_add_deploy_key', {
      repo: REPO,
      title: 'Laptop',
      key: 'ssh-ed25519 AAAAkey',
      readOnly: true,
    })
  })
})

describe('useAdminTokenSet', () => {
  function Probe() {
    return <p>{useAdminTokenSet() ? 'set' : 'none'}</p>
  }

  it('follows the admin token as Settings saves it', async () => {
    answers.github_admin_info = { token: 'none', login: null, locked: false }
    await act(async () => root.render(<Probe />))
    expect(container.textContent).toBe('none')
    answers.github_set_admin_token = { token: 'saved', login: null, locked: false }
    await act(async () => setAdminToken('ghp_x'))
    expect(container.textContent).toBe('set')
  })
})
