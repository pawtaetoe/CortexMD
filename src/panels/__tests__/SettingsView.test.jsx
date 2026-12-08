// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { SettingsView } from '../SettingsView.jsx'

vi.mock('../AgentAccessSettings.jsx', () => ({ AgentAccessSettings: () => null }))
// Server reports `serverNow` as read, as the real one does.
vi.mock('../ServerSettings.jsx', async () => {
  const { useEffect } = await import('react')
  return {
    ServerSettings: ({ onInfo }) => {
      useEffect(() => {
        if (serverNow) onInfo(serverNow)
      }, [onInfo])
      return null
    },
  }
})
vi.mock('../../github/GitHubSettings.jsx', () => ({ GitHubSettings: () => null }))
vi.mock('../../server/AccountSettings.jsx', () => ({
  AccountSettings: () => <p>Account sections</p>,
}))
vi.mock('../../peers/PeersSettings.jsx', () => ({ PeersSettings: () => <p>Peers section</p> }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, onWidth, onFont, onImportNotion, serverNow

function mount(width = 'm', importing = false) {
  act(() =>
    root.render(
      <SettingsView
        width={width}
        onWidth={onWidth}
        font={{ style: 'sans', size: 'm' }}
        onFont={onFont}
        onImportNotion={onImportNotion}
        importing={importing}
      />,
    ),
  )
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onWidth = vi.fn()
  onFont = vi.fn()
  onImportNotion = vi.fn()
  serverNow = null
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const radios = (label = 'Note width') => [
  ...container.querySelectorAll(`[role="radiogroup"][aria-label="${label}"] [role="radio"]`),
]
const key = (element, name) =>
  act(() => element.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true })))

describe('SettingsView', () => {
  it('shows Peers once Server is read, and the account sections only while paired', () => {
    mount()
    expect(container.textContent).not.toContain('Peers section')
    act(() => root.unmount())
    root = createRoot(container)
    serverNow = { enabled: true, url: 'https://notes.example.com', deviceId: null }
    mount()
    expect(container.textContent).toContain('Peers section')
    expect(container.textContent).not.toContain('Account sections')
    act(() => root.unmount())
    root = createRoot(container)
    serverNow = { ...serverNow, deviceId: 'laptop' }
    mount()
    expect(container.textContent).toContain('Account sections')
  })

  it('is a page titled Settings with the appearance choices in a named section', () => {
    mount()
    expect(container.querySelector('h1').textContent).toBe('Settings')
    const section = container.querySelector('section[aria-labelledby="appearance-heading"]')
    expect(section.querySelector('h2').textContent).toBe('Appearance')
    expect(container.querySelector('[role="dialog"]')).toBeNull()
  })

  it('shows the note width as S, M and L, with only the checked one in the tab order', () => {
    mount('m')
    expect(radios().map((radio) => radio.textContent)).toEqual(['S', 'M', 'L'])
    expect(radios().map((radio) => radio.tabIndex)).toEqual([-1, 0, -1])
    act(() => radios()[2].click())
    expect(onWidth).toHaveBeenCalledWith('l')
  })

  it('picks the next width with the arrows, wrapping round', () => {
    mount('l')
    key(radios()[2], 'ArrowRight')
    expect(onWidth).toHaveBeenLastCalledWith('s')
    key(radios()[2], 'ArrowLeft')
    expect(onWidth).toHaveBeenLastCalledWith('m')
  })

  it('sets every note’s default font and text size', () => {
    mount()
    expect(radios('Font').map((radio) => radio.textContent)).toEqual(['Sans', 'Serif', 'Mono'])
    act(() => radios('Font')[1].click())
    expect(onFont).toHaveBeenCalledWith('style', 'serif')
    act(() => radios('Text size')[0].click())
    expect(onFont).toHaveBeenCalledWith('size', 's')
  })

  it('starts Import from Notion on desktop, and not again while one runs', () => {
    mount()
    const section = container.querySelector('section[aria-labelledby="notion-heading"]')
    expect(section.querySelector('h2').textContent).toBe('Import from Notion')
    const button = section.querySelector('button')
    act(() => button.click())
    expect(onImportNotion).toHaveBeenCalledTimes(1)
    mount('m', true)
    expect(button.disabled).toBe(true)
    expect(button.textContent).toBe('Importing…')
  })
})
