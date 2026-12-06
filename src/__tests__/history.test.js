import { describe, expect, it } from 'vitest'
import { SESSION_GAP_SECONDS, formatWhen, noteVersions } from '../history.js'

const entry = (hash, replacedAt, actor = 'human', restore = false) => ({
  hash,
  replacedAt,
  actor,
  restore,
})
// Each entry was replaced by the next newer text, the newest by the file as it is.
const history = (entries, current = 'now') =>
  noteVersions({
    current,
    entries: entries.map((item, index) => ({
      replacedBy: index === 0 ? current : entries[index - 1].hash,
      ...item,
    })),
  })

describe('noteVersions', () => {
  it('has nothing to list without history', () => {
    expect(history([])).toEqual({
      deleted: false,
      deletedBy: null,
      current: null,
      versions: [],
    })
  })

  it('names another app as the author of a version it saved, and of a delete', () => {
    const edited = history([entry('v1', 2000, 'outside'), entry('v0', 1000)])
    expect(edited.current).toEqual({ savedAt: 2000, author: 'outside' })
    const deleted = history([entry('v1', 3000, 'outside'), entry('v0', 1000)], null)
    expect(deleted.deletedBy).toBe('outside')
    const binned = history([entry('v1', 3000, 'human'), entry('v0', 1000)], null)
    expect(binned.deletedBy).toBe('human')
    const recreated = history([{ ...entry('v1', 2000, 'outside'), replacedBy: null }], 'v0')
    expect(recreated.deletedBy).toBeNull()
  })

  it('has no current version once the note is deleted', () => {
    const result = history([entry('v1', 2000), entry('v0', 1000)], null)
    expect(result.deleted).toBe(true)
    expect(result.current).toBeNull()
    expect(result.versions.map((version) => version.hash)).toEqual(['v1', 'v0'])
  })

  it('credits each version to the write that made it, the oldest to no one', () => {
    const { current, versions } = history([
      entry('v2', 3000, 'agent'),
      entry('v1', 2000, 'sync'),
      entry('v0', 1000, 'human'),
    ])
    expect(current).toEqual({ savedAt: 3000, author: 'agent' })
    expect(versions).toEqual([
      { hash: 'v2', savedAt: 2000, author: 'sync', replacedAt: 3000 },
      { hash: 'v1', savedAt: 1000, author: 'human', replacedAt: 2000 },
      { hash: 'v0', savedAt: null, author: null, replacedAt: 1000 },
    ])
  })

  it('names no current author once the note was recreated after its newest entry', () => {
    // Deleted at 2000, then brought back without replacing anything.
    const recreated = history([{ ...entry('v1', 2000, 'agent'), replacedBy: null }], 'v0')
    expect(recreated.deleted).toBe(false)
    expect(recreated.current).toBeNull()
  })

  it('hides states its own author replaced while still typing', () => {
    const t = 10_000
    const { versions } = history([
      entry('typing-3', t + 3),
      entry('typing-2', t + 2),
      entry('typing-1', t + 1),
      // Kept: it stood for a while before the typing started.
      entry('paused', t),
      entry('start', t - SESSION_GAP_SECONDS),
    ])
    expect(versions.map((version) => version.hash)).toEqual(['paused', 'start'])
  })

  it('keeps a version someone else replaced, however soon', () => {
    const { versions } = history([entry('mine', 101, 'agent'), entry('before', 100)])
    expect(versions.map((version) => version.hash)).toEqual(['mine', 'before'])
  })

  it('keeps the text a restore replaced, however soon after typing', () => {
    // Typed C at 5000, then restored X at 5060, then typed on.
    const { versions } = history([
      entry('X', 5070),
      entry('C', 5060, 'human', true),
      entry('A', 5000),
      entry('X', 1000),
    ])
    expect(versions.map((version) => version.hash)).toContain('C')
  })

  it('still hides typing that an undo returned to earlier text', () => {
    const { versions } = history([entry('X', 1003), entry('Xa', 1002), entry('X', 1001)])
    expect(versions.map((version) => version.hash)).not.toContain('Xa')
  })
})

describe('formatWhen', () => {
  const now = new Date(2026, 2, 10, 15, 0)
  const at = (...parts) => new Date(...parts).getTime() / 1000

  it('names today and yesterday', () => {
    expect(formatWhen(at(2026, 2, 10, 9, 5), now, 'en-US')).toBe('Today, 9:05 AM')
    expect(formatWhen(at(2026, 2, 9, 23, 30), now, 'en-US')).toBe('Yesterday, 11:30 PM')
  })

  it('shows the date otherwise, with the year only when it differs', () => {
    expect(formatWhen(at(2026, 2, 4, 15, 42), now, 'en-US')).toBe('Mar 4, 3:42 PM')
    expect(formatWhen(at(2025, 11, 31, 8, 0), now, 'en-US')).toBe('Dec 31, 2025, 8:00 AM')
  })
})
