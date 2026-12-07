// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { noteToReopen } from '../../pages/lastNote.js'
import { switchVault } from '../vaultSwitch.js'

const INFO = { root: '/home/me/Work', name: 'Work' }
const ITEMS = [{ path: 'plan.md', title: 'Plan' }]

function steps(overrides = {}) {
  const calls = []
  return {
    calls,
    flushOpen: vi.fn(async () => calls.push('flush')),
    open: vi.fn(async () => {
      calls.push('open')
      return INFO
    }),
    listNotes: vi.fn(async () => ITEMS),
    readNote: vi.fn(async () => ({ body: 'Steps' })),
    noteToReopen: vi.fn((items) => items[0]),
    ...overrides,
  }
}

describe('switchVault', () => {
  it('saves the open note, then opens the vault with its list and last note', async () => {
    const given = steps()
    const result = await switchVault(given)
    expect(given.calls).toEqual(['flush', 'open'])
    expect(given.noteToReopen).toHaveBeenCalledWith(ITEMS, INFO.root)
    expect(result).toEqual({
      info: INFO,
      items: ITEMS,
      last: { entry: ITEMS[0], note: { body: 'Steps' } },
    })
  })

  it('opens nothing while the open note’s edits can’t be saved', async () => {
    const unsaved = new Error('Couldn’t save')
    const given = steps({ flushOpen: vi.fn(async () => Promise.reject(unsaved)) })
    await expect(switchVault(given)).rejects.toBe(unsaved)
    expect(given.open).not.toHaveBeenCalled()
  })

  it('still switches when the new vault can’t be listed', async () => {
    const given = steps({ listNotes: vi.fn(async () => Promise.reject(new Error('busy'))) })
    expect(await switchVault(given)).toEqual({ info: INFO, items: null, last: null })
  })

  it('reopens a last note the new vault renamed on opening at its new name', async () => {
    localStorage.setItem(`cortexmd.lastNote:${INFO.root}`, 'plan:q3.md')
    const info = { ...INFO, renamed: [{ from: 'plan:q3.md', to: 'plan.md', linksUpdated: true }] }
    const given = steps({ open: vi.fn(async () => info), noteToReopen })
    expect((await switchVault(given)).last.entry).toEqual(ITEMS[0])
    localStorage.clear()
  })

  it('opens without a note when there is none to reopen or it can’t be read', async () => {
    const none = await switchVault(steps({ noteToReopen: () => null }))
    expect(none.last).toBe(null)
    const unreadable = await switchVault(
      steps({ readNote: vi.fn(async () => Promise.reject(new Error('gone'))) }),
    )
    expect(unreadable.last).toBe(null)
  })
})
