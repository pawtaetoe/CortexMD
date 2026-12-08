// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ChangesView, changeAuthor, changeSummary } from '../ChangesView.jsx'
import { MembersSheet, memberSuggestions } from '../MembersSheet.jsx'
import { SpaceMenu } from '../SpaceMenu.jsx'
import { editingText } from '../useSpaces.js'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const SPACE = {
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 2,
}
const MEMBERS = [
  { user: 'alice', name: 'Alice', email: 'alice@example.com', role: 'owner', guest: false },
  { user: 'bob', name: 'Bob', email: 'bob@example.com', role: 'editor', guest: false },
]

let root, container, answers

// Answers each command from `answers`: a value or a function of the args.
function answer(command, args) {
  const found = answers[command]
  return Promise.resolve(typeof found === 'function' ? found(args) : (found ?? null))
}

beforeEach(() => {
  vi.clearAllMocks()
  answers = { space_members: MEMBERS, peers_list: { peers: [] } }
  invoke.mockImplementation(answer)
  container = document.createElement('div')
  document.body.append(container)
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

async function render(element) {
  await act(async () => root.render(element))
  await act(async () => {})
}

const button = (name) =>
  [...document.querySelectorAll('button')].find((each) => each.textContent.trim() === name)

describe('who is editing', () => {
  it('names up to three, then counts the rest', () => {
    const users = ['Ann', 'Ben', 'Cy', 'Di'].map((name) => ({ name }))
    expect(editingText(users.slice(0, 1))).toBe('Ann is editing')
    expect(editingText(users.slice(0, 2))).toBe('Ann and Ben are editing')
    expect(editingText(users.slice(0, 3))).toBe('Ann, Ben and Cy are editing')
    expect(editingText(users)).toBe('Ann, Ben and 2 others are editing')
  })
})

describe('the space menu', () => {
  const items = () =>
    [...document.querySelectorAll('[role^="menuitem"]')].map((item) =>
      item.textContent.replace('✓', '').trim(),
    )

  it('gives its owner everything, the agent access checked', async () => {
    const opener = document.createElement('button')
    const anchor = { left: 0, top: 0, bottom: 0 }
    await render(
      <SpaceMenu space={SPACE} anchor={anchor} opener={opener} onRun={vi.fn()} onClose={vi.fn()} />,
    )
    expect(items()).toEqual([
      'Members…',
      'Recent changes',
      'Rename',
      'Read and write',
      'Read only',
      'None',
      'Transfer ownership…',
      'Move back to personal…',
      'Delete space…',
    ])
    const checked = document.querySelector('[aria-checked="true"]')
    expect(checked.textContent).toContain('Read and write')
  })

  it('gives a member only its members and changes, saying why', async () => {
    const opener = document.createElement('button')
    const anchor = { left: 0, top: 0, bottom: 0 }
    await render(
      <SpaceMenu
        space={{ ...SPACE, role: 'viewer' }}
        anchor={anchor}
        opener={opener}
        onRun={vi.fn()}
        onClose={vi.fn()}
      />,
    )
    expect(items()).toEqual(['Members…', 'Recent changes'])
    expect(document.body.textContent).toContain('Only its owner can change this space.')
  })
})

describe('the members sheet', () => {
  it('suggests peers first, then the server’s people, never members', () => {
    const peers = [
      { id: 1, name: 'Bob', email: 'bob@example.com' },
      { id: 2, name: 'Cat', email: 'cat@example.com' },
    ]
    const people = [
      { user: 'cat', name: 'Cat', email: 'CAT@example.com' },
      { user: 'dan', name: 'Dan', email: 'dan@example.com' },
    ]
    const found = memberSuggestions('', peers, people, MEMBERS)
    expect(found.map((person) => person.name)).toEqual(['Cat', 'Dan'])
    expect(found[0].user).toBeNull()
    expect(memberSuggestions('da', peers, people, MEMBERS).map((each) => each.name)).toEqual([
      'Dan',
    ])
  })

  it('lets its owner change a role and add someone by email', async () => {
    const onChanged = vi.fn()
    answers.add_space_member = { member: { name: 'Eve' }, invite: null }
    await render(
      <MembersSheet
        space={SPACE}
        self="alice"
        admin={false}
        onChanged={onChanged}
        onClose={vi.fn()}
      />,
    )
    expect(document.body.textContent).toContain('You')
    const role = document.querySelector('select[aria-label="Role for Bob"]')
    await act(async () => {
      role.value = 'viewer'
      role.dispatchEvent(new Event('change', { bubbles: true }))
    })
    expect(invoke).toHaveBeenCalledWith('set_space_role', {
      slug: 'team',
      user: 'bob',
      role: 'viewer',
    })

    const field = document.querySelector('input[placeholder="Name or email"]')
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    await act(async () => {
      setValue.call(field, 'eve@example.com')
      field.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => button('Add').click())
    expect(invoke).toHaveBeenCalledWith('add_space_member', {
      slug: 'team',
      email: 'eve@example.com',
      role: 'editor',
    })
    expect(onChanged).toHaveBeenCalled()
    expect(document.body.textContent).toContain('Added Eve as an editor.')
  })

  it('shows a viewer who is in it, with nothing to change', async () => {
    await render(
      <MembersSheet
        space={{ ...SPACE, role: 'viewer' }}
        self="bob"
        admin={false}
        onChanged={vi.fn()}
        onClose={vi.fn()}
      />,
    )
    expect(document.body.textContent).toContain('Alice')
    expect(document.querySelector('select')).toBeNull()
    expect(button('Remove…')).toBeUndefined()
  })
})

describe('recent changes', () => {
  it('names who made a change, and their agent', () => {
    const change = { user: 'bob', name: 'Bob', actor: 'human' }
    expect(changeAuthor(change, 'alice')).toBe('Bob')
    expect(changeAuthor({ ...change, actor: 'agent' }, 'alice')).toBe('Bob’s agent')
    expect(changeAuthor({ ...change, actor: 'agent' }, 'bob')).toBe('Your agent')
    expect(changeAuthor(change, 'bob')).toBe('You')
  })

  it('says whether a change made, deleted or edited its page', () => {
    expect(changeSummary({ before: null, after: 'Plan\n' })).toBe('This change made the page.')
    expect(changeSummary({ before: 'Plan\n', after: null })).toBe('This change deleted the page.')
    expect(changeSummary({ before: 'Plan\n', after: 'Plan\nSteps\n' })).toContain('added')
  })

  it('lists them and opens a page from its diff', async () => {
    answers.space_changes = [
      { commit: 'x1', at: 1000, path: 'Plan.md', user: 'bob', name: 'Bob', actor: 'agent' },
    ]
    const onOpen = vi.fn()
    const titles = new Map([['space:team:Plan.md', 'Plan']])
    await render(
      <ChangesView
        space={SPACE}
        slug="team"
        self="alice"
        titles={titles}
        version={1}
        onOpen={onOpen}
      />,
    )
    expect(invoke).toHaveBeenCalledWith('space_changes', { slug: 'team' })
    expect(document.body.textContent).toContain('Bob’s agent')
    answers.space_change_versions = {
      before: 'Plan\n',
      after: 'Plan\nSteps\n',
      hunks: [
        [
          { kind: 'same', text: 'Plan' },
          { kind: 'added', text: 'Steps' },
        ],
      ],
    }
    await act(async () => document.querySelector('[aria-expanded="false"]').click())
    await act(async () => {})
    // The diff comes from the server's history of that commit, not this device's.
    expect(invoke).toHaveBeenCalledWith('space_change_versions', {
      path: 'space:team:Plan.md',
      commit: 'x1',
    })
    expect(document.body.textContent).toContain('what this change added')
    expect(document.body.textContent).toContain('Steps')
    await act(async () => button('Open Plan').click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'space:team:Plan.md', title: 'Plan' })
  })
})
