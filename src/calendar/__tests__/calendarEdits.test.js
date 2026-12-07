import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createEvent, moveEvent } from '../calendarEdits.js'
import { createNote, createSubPage, editProperties } from '../../vault/vault.js'

vi.mock('../../vault/vault.js', () => ({
  createNote: vi.fn(async (title) => ({ path: 'standup.md', title })),
  createSubPage: vi.fn(async (parent, title) => ({ path: 'work/standup.md', title })),
  editProperties: vi.fn(async () => 'r2'),
  errorMessage: (error) => error.message,
}))

beforeEach(() => {
  vi.clearAllMocks()
})

describe('calendar edits through the vault’s writes', () => {
  it('makes an event page at the top level with its date and times in one write', async () => {
    const page = await createEvent({
      title: 'Standup',
      date: '2026-12-10',
      time: '09:00',
      endTime: '09:15',
      parent: null,
    })
    expect(page).toEqual({ path: 'standup.md', title: 'Standup' })
    expect(createNote).toHaveBeenCalledWith('Standup', {
      date: '2026-12-10',
      time: '09:00',
      end_time: '09:15',
    })
    expect(editProperties).not.toHaveBeenCalled()
  })

  it('puts an all-day event inside a picked page, and drops an end time with no start', async () => {
    await createEvent({
      title: 'Standup',
      date: '2026-12-10',
      time: '',
      endTime: '10:00',
      parent: 'work.md',
    })
    expect(createSubPage).toHaveBeenCalledWith('work.md', 'Standup', { date: '2026-12-10' })
    expect(createNote).not.toHaveBeenCalled()
  })

  it('moves an event, keeping how many days it lasts', async () => {
    const trip = { path: 'trip.md', title: 'Trip', date: '2026-12-30', end: '2027-01-02' }
    expect(await moveEvent(trip, '2027-01-04')).toBe(true)
    expect(editProperties).toHaveBeenCalledWith('trip.md', [
      ['date', '2027-01-04'],
      ['end', '2027-01-07'],
    ])
    const call = { path: 'call.md', title: 'Call', date: '2026-12-10', end: '2026-12-10' }
    expect(await moveEvent(call, '2026-12-10')).toBe(false)
    expect(editProperties).toHaveBeenCalledTimes(1)
  })

  it('drops the end of a one-day event, so an `end` left in the page can’t stretch it', async () => {
    // `end: 2026-12-10` in the file, or an earlier one the index ignored.
    const call = { path: 'call.md', title: 'Call', date: '2026-12-10', end: '2026-12-10' }
    await moveEvent(call, '2026-12-08')
    expect(editProperties).toHaveBeenCalledWith('call.md', [
      ['date', '2026-12-08'],
      ['end', null],
    ])
  })

  it('says which event wasn’t moved, and why', async () => {
    editProperties.mockRejectedValueOnce(new Error('This page changed in another app meanwhile.'))
    const call = { path: 'call.md', title: 'Call', date: '2026-12-10', end: '2026-12-10' }
    await expect(moveEvent(call, '2026-12-11')).rejects.toThrow(
      '“Call” wasn’t moved. This page changed in another app meanwhile.',
    )
  })
})
