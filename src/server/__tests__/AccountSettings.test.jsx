// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AccountSettings } from '../AccountSettings.jsx'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const ME = {
  user: 'alice',
  name: 'Alice',
  email: 'alice@example.com',
  admin: true,
  guest: false,
  deviceId: 'laptop',
  canEmail: false,
}
const DEVICES = [
  { deviceId: 'laptop', name: 'Laptop', createdAt: 1, lastSeenAt: 2, current: true },
  { deviceId: 'phone', name: 'Phone', createdAt: 1, lastSeenAt: null, current: false },
]
const PEOPLE = [
  { user: 'alice', name: 'Alice', email: ME.email, admin: true, guest: false, devices: 2 },
  {
    user: 'bob',
    name: 'Bob',
    email: 'bob@example.com',
    admin: false,
    guest: true,
    devices: 0,
    invitePending: true,
  },
]

let root, container, answers, onSignedOut

// Answers each command from `answers`: a value, a function of the args, or `{ reject }`.
function answer(command, args) {
  const found = command in answers ? answers[command] : null
  if (typeof found === 'function') return found(args)
  if (found?.reject) return Promise.reject(found.reject)
  return Promise.resolve(found)
}

beforeEach(async () => {
  vi.clearAllMocks()
  answers = {
    server_me: ME,
    server_devices: DEVICES,
    server_agent_tokens: [],
    server_people: PEOPLE,
  }
  invoke.mockImplementation(answer)
  onSignedOut = vi.fn()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  await act(async () => root.render(<AccountSettings onSignedOut={onSignedOut} />))
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const section = (title) =>
  [...container.querySelectorAll('section')].find(
    (each) => each.querySelector('h2')?.textContent === title,
  )
const button = (within, name) =>
  [...within.querySelectorAll('button')].find((each) => each.textContent === name)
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
const sheet = () => document.querySelector('[role="alertdialog"]')
const confirm = () =>
  act(async () => {
    sheet().requestSubmit()
  })

describe('AccountSettings', () => {
  it('shows who this device is signed in as, with the admin badge', () => {
    const account = section('Account')
    expect(account.textContent).toContain('Alice')
    expect(account.textContent).toContain('alice@example.com')
    expect(account.textContent).toContain('Admin')
  })

  it('marks this device, and revoking it signs out here', async () => {
    const devices = section('Devices')
    const rows = [...devices.querySelectorAll('li')]
    expect(rows[0].textContent).toContain('This device')
    expect(rows[1].textContent).not.toContain('This device')
    const after = { enabled: true, url: 'https://notes.example.com', deviceId: null }
    answers.server_revoke_device = () => Promise.resolve(after)
    await click(button(rows[0], 'Revoke…'))
    expect(sheet().textContent).toContain('signs out of the server')
    await confirm()
    expect(invoke).toHaveBeenCalledWith('server_revoke_device', { deviceId: 'laptop' })
    expect(onSignedOut).toHaveBeenCalledWith(after)
  })

  it('revokes another device and reads the list again', async () => {
    answers.server_revoke_device = null
    await click(button(section('Devices').querySelectorAll('li')[1], 'Revoke…'))
    await confirm()
    expect(onSignedOut).not.toHaveBeenCalled()
    expect(section('Devices').textContent).toContain('Revoked Phone.')
  })

  it('shows a pairing code for another device with the time it has left', async () => {
    answers.server_device_code = { code: 'ABCD-1234', expiresAt: Date.now() / 1000 + 300 }
    await click(button(section('Devices'), 'Add device'))
    const devices = section('Devices')
    expect(devices.textContent).toContain('ABCD-1234')
    expect(devices.textContent).toMatch(/Works for [45]:\d\d more/)
  })

  it('shows a new agent token once, then only its name', async () => {
    answers.server_create_agent_token = { id: 7, name: 'Claude', token: 'secret-token' }
    const tokens = section('Agent tokens')
    expect(tokens.textContent).toContain('No agent tokens yet')
    await type(tokens.querySelector('input'), 'Claude')
    await act(async () => tokens.querySelector('form').requestSubmit())
    expect(invoke).toHaveBeenCalledWith('server_create_agent_token', { name: 'Claude' })
    expect(section('Agent tokens').textContent).toContain('secret-token')
    await click(button(section('Agent tokens'), 'Done'))
    expect(section('Agent tokens').textContent).not.toContain('secret-token')
  })

  it('lists people for the admin, with their badges, and never offers to remove the admin', () => {
    const people = section('People')
    const [alice, bob] = people.querySelectorAll('li')
    expect(button(alice, 'Remove…')).toBeUndefined()
    expect(bob.textContent).toContain('Guest')
    expect(bob.textContent).toContain('Invite pending')
    expect(button(bob, 'Make full user')).toBeDefined()
    expect(people.textContent).toContain('can’t send email')
  })

  it('gives the invite link to send when the server can’t email', async () => {
    answers.server_invite_person = {
      user: 'carol',
      link: 'cortexmd://join?server=https%3A%2F%2Fnotes.example.com&code=C0DE',
      emailed: false,
    }
    const people = section('People')
    const [name, email] = people.querySelectorAll('form input')
    await type(name, 'Carol')
    await type(email, 'carol@example.com')
    await act(async () => people.querySelector('form').requestSubmit())
    expect(invoke).toHaveBeenCalledWith('server_invite_person', {
      name: 'Carol',
      email: 'carol@example.com',
    })
    expect(section('People').textContent).toContain('Send this link to Carol')
    expect(section('People').textContent).toContain('cortexmd://join?server=')
  })

  it('asks for the name typed before removing someone', async () => {
    answers.server_remove_person = null
    await click(button(section('People').querySelectorAll('li')[1], 'Remove…'))
    expect(sheet().textContent).toContain('Remove Bob from the server?')
    await confirm()
    expect(invoke).not.toHaveBeenCalledWith('server_remove_person', { user: 'bob' })
    await type(sheet().querySelector('input'), 'Bob')
    await confirm()
    expect(invoke).toHaveBeenCalledWith('server_remove_person', { user: 'bob' })
  })
})

describe('AccountSettings for a guest', () => {
  it('shows no People section', async () => {
    answers.server_me = { ...ME, admin: false, guest: true }
    await act(async () => root.render(<AccountSettings key="guest" onSignedOut={onSignedOut} />))
    expect(section('Account').textContent).toContain('Guest')
    expect(section('People')).toBeUndefined()
  })
})
