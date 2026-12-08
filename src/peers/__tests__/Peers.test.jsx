// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AddToPeersOffer, PeerPicks } from '../PeerPicks.jsx'
import { PeersSettings } from '../PeersSettings.jsx'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const ALICE = { id: '1', name: 'Alice', email: 'a@example.com', user: 'alice', githubLogin: 'al' }
const BOB = { id: '2', name: 'Bob', email: 'b@example.com', user: null, githubLogin: null }

let root, container, answers

function answer(command, args) {
  const found = command in answers ? answers[command] : null
  if (typeof found === 'function') return found(args)
  if (found?.reject) return Promise.reject(found.reject)
  return Promise.resolve(found)
}

const render = (element) => act(async () => root.render(element))

beforeEach(() => {
  vi.clearAllMocks()
  answers = { peers_list: { peers: [ALICE, BOB], kept: 'server' } }
  invoke.mockImplementation(answer)
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const button = (name, within = container) =>
  [...within.querySelectorAll('button')].find((each) => each.textContent === name)
const labelled = (name) => container.querySelector(`[aria-label="${name}"]`)
const input = (label) =>
  [...container.querySelectorAll('label')]
    .find((each) => each.textContent.startsWith(label))
    ?.querySelector('input')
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
const submit = (form) =>
  act(async () => {
    form.requestSubmit()
  })

describe('PeersSettings', () => {
  it('lists peers with their GitHub usernames and who is on the server', async () => {
    await render(<PeersSettings version="v" />)
    const [alice, bob] = container.querySelectorAll('li')
    expect(alice.textContent).toContain('On your server')
    expect(alice.textContent).toContain('GitHub @al')
    expect(bob.textContent).not.toContain('On your server')
  })

  it('adds a peer and reads the list again', async () => {
    answers.peer_add = { ...BOB, id: '3', name: 'Carol' }
    await render(<PeersSettings version="v" />)
    await type(input('Name'), 'Carol')
    await type(input('Email'), 'c@example.com')
    await submit(button('Add').closest('form'))
    expect(invoke).toHaveBeenCalledWith('peer_add', {
      name: 'Carol',
      email: 'c@example.com',
      githubLogin: null,
    })
    expect(invoke.mock.calls.filter(([command]) => command === 'peers_list')).toHaveLength(2)
    expect(container.textContent).toContain('Added Carol.')
  })

  it('says when they are kept on this device', async () => {
    answers.peers_list = { peers: [], kept: 'device' }
    await render(<PeersSettings version="v" />)
    expect(container.textContent).toContain('No peers yet')
    expect(container.textContent).toContain('Kept on this device')
  })

  it('shows the list as last read, without changes, while the server is away', async () => {
    answers.peers_list = { peers: [ALICE], kept: 'saved' }
    await render(<PeersSettings version="v" />)
    expect(container.textContent).toContain('as last read')
    expect(button('Edit').disabled).toBe(true)
    expect(button('Add')).toBeUndefined()
  })
})

describe('PeerPicks', () => {
  it('offers peers with a username first and the rest to name, leaving out those taken', async () => {
    const onPick = vi.fn()
    await render(<PeerPicks peers={[BOB, ALICE]} taken={[]} onPick={onPick} />)
    const picks = [...container.querySelectorAll('li button')]
    expect(picks.map((each) => each.textContent)).toEqual(['Alice@al', 'BobAdd GitHub username'])
    await click(picks[0])
    expect(onPick).toHaveBeenCalledWith('al')
    await render(<PeerPicks peers={[BOB, ALICE]} taken={['AL']} onPick={onPick} />)
    expect(container.textContent).not.toContain('@al')
  })

  it('saves a username to the peer, then picks it', async () => {
    const onPick = vi.fn()
    const onChanged = vi.fn()
    answers.peer_edit = { ...BOB, githubLogin: 'bobby' }
    await render(<PeerPicks peers={[BOB]} onPick={onPick} onChanged={onChanged} />)
    await click(labelled('Add GitHub username for Bob'))
    await type(input('Bob’s GitHub username'), 'bobby')
    await submit(button('Save and pick').closest('form'))
    expect(invoke).toHaveBeenCalledWith('peer_edit', { id: '2', githubLogin: 'bobby' })
    expect(onChanged).toHaveBeenCalled()
    expect(onPick).toHaveBeenCalledWith('bobby')
  })

  it('shows nothing without peers', async () => {
    await render(<PeerPicks peers={[]} onPick={vi.fn()} />)
    expect(container.innerHTML).toBe('')
  })
})

describe('AddToPeersOffer', () => {
  it('keeps a typed username as a peer once asked', async () => {
    const onDone = vi.fn()
    answers.peer_add = { id: '9', name: 'Dana', email: 'd@example.com', githubLogin: 'dana' }
    await render(<AddToPeersOffer login="dana" onDone={onDone} />)
    expect(container.textContent).toContain('Keep @dana in your Peers')
    await click(button('Add to Peers'))
    expect(input('GitHub username').value).toBe('dana')
    await type(input('Email'), 'd@example.com')
    await submit(container.querySelector('form'))
    expect(invoke).toHaveBeenCalledWith('peer_add', {
      name: 'dana',
      email: 'd@example.com',
      githubLogin: 'dana',
    })
    expect(onDone).toHaveBeenCalledWith('Added Dana to Peers.')
  })

  it('goes away quietly on Not now', async () => {
    const onDone = vi.fn()
    await render(<AddToPeersOffer login="dana" onDone={onDone} />)
    await click(button('Not now'))
    expect(onDone).toHaveBeenCalledWith('')
    expect(invoke).not.toHaveBeenCalled()
  })
})
