// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { SyncIndicator } from '../SyncIndicator.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const show = (status) => act(() => root.render(<SyncIndicator status={status} />))
const mark = () => container.querySelector('[role="img"]')

describe('SyncIndicator', () => {
  it('shows nothing before anything is known, or before a first sync', () => {
    show(null)
    expect(mark()).toBeNull()
    show({ reach: 'online', state: 'idle', lastSynced: null })
    expect(mark()).toBeNull()
    // The slot stays, so the heading doesn't shift when a mark arrives.
    expect(container.firstChild).not.toBeNull()
  })

  it('turns while syncing, whatever the server last said', () => {
    show({ reach: 'offline', state: 'syncing', lastSynced: null })
    expect(mark().dataset.sync).toBe('syncing')
    expect(mark().getAttribute('aria-label')).toBe('Syncing…')
    expect(mark().querySelector('svg').getAttribute('class')).toContain(
      'motion-reduce:animate-none',
    )
  })

  it('says offline, with when it last synced', () => {
    show({ reach: 'offline', state: 'idle', lastSynced: 1_700_000_000 })
    expect(mark().dataset.sync).toBe('offline')
    expect(mark().getAttribute('aria-label')).toMatch(/^Offline\..*Last synced /)
    expect(mark().title).toBe(mark().getAttribute('aria-label'))
  })

  it('asks for an update when the server needs a newer CortexMD', () => {
    show({ reach: 'online', state: 'updateRequired', lastSynced: 1_700_000_000 })
    expect(mark().dataset.sync).toBe('attention')
    expect(mark().getAttribute('aria-label')).toBe('Update CortexMD to keep syncing')
  })

  it('asks to pair again when the server refuses the device', () => {
    show({ reach: 'refused', state: 'idle', lastSynced: 1_700_000_000 })
    expect(mark().dataset.sync).toBe('attention')
    expect(mark().getAttribute('aria-label')).toContain('Pair it again in Settings')
  })

  it('says when this device couldn’t sync', () => {
    show({ reach: 'online', state: 'failed', lastSynced: null })
    expect(mark().dataset.sync).toBe('attention')
    expect(mark().getAttribute('aria-label')).toContain('tries again')
  })

  it('shows a quiet tick with the time once synced', () => {
    show({ reach: 'online', state: 'idle', lastSynced: 1_700_000_000 })
    expect(mark().dataset.sync).toBe('synced')
    expect(mark().getAttribute('aria-label')).toMatch(/^Last synced /)
  })
})
