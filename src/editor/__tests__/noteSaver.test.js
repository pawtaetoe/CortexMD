import { afterEach, describe, expect, it, vi } from 'vitest'
import { IN_USE_RETRY_MS, NoteSaver } from '../noteSaver.js'

const FRONTMATTER = '---\ntitle: T\n---\n'
const parts = (body, frontmatter = FRONTMATTER) => ({
  frontmatter,
  body,
  review: '',
  properties: { title: 'T' },
})

// Stand-in for the Rust edit: appends `key: value` lines, which is enough to see the order.
const fakeEdit = async (frontmatter, edits) => ({
  frontmatter: edits.reduce(
    (block, [key, value]) => block.replace(/---\n$/, `${key}: ${value}\n---\n`),
    frontmatter,
  ),
  properties: {},
})

// An editor stand-in plus a saver whose `save` answers from `responses` in order.
function setup(loaded, responses, { editFrontmatter = fakeEdit, base = parts(loaded) } = {}) {
  const editor = { body: loaded, shown: null }
  const calls = []
  const reports = []
  const statuses = []
  const saver = new NoteSaver({
    base,
    save: async (base, frontmatter, body) => {
      calls.push({ base: base.body, frontmatter, body })
      const next = responses.shift()
      if (next instanceof Error) throw next
      return typeof next === 'function' ? next(body, frontmatter) : next
    },
    editFrontmatter,
    currentBody: () => editor.body,
    applyNote: (note) => {
      if (note.body !== undefined) editor.body = note.body
      editor.shown = note
    },
    report: (status) => {
      reports.push(status.kind)
      statuses.push(status)
    },
    delayMs: 800,
  })
  return { editor, calls, reports, statuses, saver }
}

const saved = (body, merged = false, frontmatter = FRONTMATTER) => ({
  status: 'saved',
  note: parts(body, frontmatter),
  merged,
})

afterEach(() => {
  vi.useRealTimers()
})

describe('NoteSaver body edits', () => {
  it('does not save a note that was never edited', async () => {
    const { calls, saver } = setup('A\n', [])
    await saver.flush()
    expect(calls).toEqual([])
  })

  it('saves an edit once the typing pause has passed', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [saved('AB\n')])
    editor.body = 'AB\n'
    saver.schedule()
    await vi.advanceTimersByTimeAsync(799)
    expect(calls).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    expect(calls).toEqual([{ base: 'A\n', frontmatter: FRONTMATTER, body: 'AB\n' }])
  })

  it('uses the saved note as the next base', async () => {
    const { editor, calls, saver } = setup('A\n', [saved('AB\n'), saved('ABC\n')])
    editor.body = 'AB\n'
    await saver.flush()
    editor.body = 'ABC\n'
    await saver.flush()
    expect(calls[1]).toMatchObject({ base: 'AB\n', body: 'ABC\n' })
  })

  it('shows a clean merge when nothing changed meanwhile', async () => {
    const { editor, reports, saver } = setup('A\n', [saved('Z\nAB\n', true)])
    editor.body = 'AB\n'
    await saver.flush()
    expect(editor.body).toBe('Z\nAB\n')
    expect(reports).toEqual(['saving', 'saved'])
  })

  it('merges again from the old base when typing continued during a merge', async () => {
    const { editor, calls, saver } = setup('A\n', [
      (body) => {
        // The user types while the first save is in flight.
        editor.body = 'ABC\n'
        return saved(`Z\n${body}`, true)
      },
      saved('Z\nABC\n', true),
    ])
    editor.body = 'AB\n'
    await saver.flush()
    expect(calls.map(({ base, body }) => [base, body])).toEqual([
      ['A\n', 'AB\n'],
      ['A\n', 'ABC\n'],
    ])
    expect(editor.body).toBe('Z\nABC\n')
  })

  it('runs a save requested during another right after it', async () => {
    let finish
    const { editor, calls, saver } = setup('A\n', [
      () => new Promise((resolve) => (finish = () => resolve(saved('AB\n')))),
      saved('ABC\n'),
    ])
    editor.body = 'AB\n'
    const first = saver.flush()
    editor.body = 'ABC\n'
    const second = saver.flush()
    expect(calls).toHaveLength(1)
    finish()
    await Promise.all([first, second])
    expect(calls[1]).toMatchObject({ base: 'AB\n', body: 'ABC\n' })
  })

  it('shows the file as it stands after a conflict', async () => {
    const conflict = { status: 'conflict', note: parts('Theirs\n'), copy: 'a.conflict-d.md' }
    const { editor, reports, saver } = setup('A\n', [conflict])
    editor.body = 'Mine\n'
    await saver.flush()
    expect(editor.body).toBe('Theirs\n')
    expect(reports).toEqual(['saving', 'conflict'])
  })

  it('stops saving once the note is deleted elsewhere', async () => {
    const deleted = { status: 'deleted', copy: 'a.conflict-d.md' }
    const { editor, calls, reports, saver } = setup('A\n', [deleted])
    editor.body = 'B\n'
    await saver.flush()
    editor.body = 'C\n'
    await saver.flush()
    expect(calls).toHaveLength(1)
    expect(reports).toEqual(['saving', 'deleted'])
  })

  it('reports a failed save and retries it on the next flush', async () => {
    const { editor, calls, reports, saver } = setup('A\n', [new Error('disk full'), saved('B\n')])
    editor.body = 'B\n'
    await saver.flush()
    await saver.flush()
    expect(reports).toEqual(['saving', 'error', 'saving', 'saved'])
    expect(calls).toHaveLength(2)
  })

  it('does not retry other failures on its own', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [new Error('disk full'), saved('B\n')])
    editor.body = 'B\n'
    await saver.flush()
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS * 3)
    expect(calls).toHaveLength(1)
  })
})

describe('NoteSaver with the file open in another app', () => {
  const inUse = () =>
    Object.assign(new Error('“a.md” is open in another app.'), { code: 'FILE_IN_USE' })

  it('saves again on its own, quietly, until the file is free', async () => {
    vi.useFakeTimers()
    const { editor, calls, reports, saver } = setup('A\n', [inUse(), inUse(), saved('AB\n')])
    editor.body = 'AB\n'
    await saver.flush()
    expect(reports).toEqual(['saving', 'error'])
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS - 1)
    expect(calls).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(calls).toHaveLength(2)
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS)
    // The error stays up through each retry, with no Saving… between.
    expect(reports).toEqual(['saving', 'error', 'error', 'saved'])
    expect(calls.map(({ base, body }) => [base, body])).toEqual([
      ['A\n', 'AB\n'],
      ['A\n', 'AB\n'],
      ['A\n', 'AB\n'],
    ])
    expect(saver.hasUnsaved).toBe(false)
  })

  it('keeps typing done while it waits, and saves it with the retry', async () => {
    vi.useFakeTimers()
    const { editor, calls, reports, saver } = setup('A\n', [inUse(), saved('ABC\n')])
    editor.body = 'AB\n'
    await saver.flush()
    editor.body = 'ABC\n'
    saver.schedule()
    // Typing does not bring the try forward, nor show Saving… again.
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS - 1)
    expect(calls).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(calls).toHaveLength(2)
    expect(calls[1]).toMatchObject({ base: 'A\n', body: 'ABC\n' })
    expect(reports).toEqual(['saving', 'error', 'saved'])
    expect(editor.body).toBe('ABC\n')
    expect(saver.hasUnsaved).toBe(false)
  })

  it('saves at once when asked to, while it waits', async () => {
    vi.useFakeTimers()
    const { editor, calls, reports, saver } = setup('A\n', [inUse(), saved('AB\n')])
    editor.body = 'AB\n'
    await saver.flush()
    await saver.flush()
    expect(calls).toHaveLength(2)
    expect(reports).toEqual(['saving', 'error', 'saving', 'saved'])
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS * 2)
    expect(calls).toHaveLength(2)
  })

  it('tries once more when the editor leaves, then stops', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [inUse(), inUse()])
    editor.body = 'AB\n'
    await saver.flush()
    await saver.leave()
    expect(calls).toHaveLength(2)
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS * 2)
    expect(calls).toHaveLength(2)
  })

  it('stops retrying once the note is closed', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [inUse()])
    editor.body = 'AB\n'
    await saver.flush()
    saver.close()
    await vi.advanceTimersByTimeAsync(IN_USE_RETRY_MS * 2)
    expect(calls).toHaveLength(1)
  })
})

describe('NoteSaver property edits', () => {
  it('writes queued properties into the frontmatter of one save', async () => {
    vi.useFakeTimers()
    const withStatus = '---\ntitle: T\nstatus: done\ntags: x\n---\n'
    const { calls, saver } = setup('A\n', [saved('A\n', false, withStatus)])
    saver.setProperty('status', 'done')
    saver.setProperty('tags', 'x')
    await vi.advanceTimersByTimeAsync(800)
    expect(calls).toEqual([{ base: 'A\n', frontmatter: withStatus, body: 'A\n' }])
  })

  it('saves properties and body together', async () => {
    const { editor, calls, saver } = setup('A\n', [saved('B\n')])
    editor.body = 'B\n'
    saver.setProperty('status', 'done')
    await saver.flush()
    expect(calls).toEqual([
      { base: 'A\n', frontmatter: '---\ntitle: T\nstatus: done\n---\n', body: 'B\n' },
    ])
  })

  it('drops a refused edit, shows the old properties and stops saving', async () => {
    const refuse = async () => {
      throw new Error('FRONTMATTER_INVALID')
    }
    const { editor, calls, reports, saver } = setup('A\n', [], { editFrontmatter: refuse })
    saver.setProperty('title', 'X')
    await saver.flush()
    await saver.flush()
    expect(calls).toEqual([])
    expect(editor.shown.properties).toEqual({ title: 'T' })
    expect(reports).toEqual(['saving', 'propertyRefused'])
  })

  it('still saves the body when a property edit is refused', async () => {
    const refuse = async () => {
      throw new Error('FRONTMATTER_INVALID')
    }
    const { editor, calls, reports, saver } = setup('A\n', [saved('B\n')], {
      editFrontmatter: refuse,
    })
    editor.body = 'B\n'
    saver.setProperty('title', 'X')
    await saver.flush()
    expect(calls).toEqual([{ base: 'A\n', frontmatter: FRONTMATTER, body: 'B\n' }])
    expect(reports).toEqual(['saving', 'saved', 'propertyRefused'])
  })

  it('reports the keys a save wrote, even after a failed save', async () => {
    const { statuses, saver } = setup('A\n', [new Error('disk full'), saved('A\n')])
    saver.setProperty('title', 'X')
    await saver.flush()
    await saver.flush()
    expect(statuses.at(-1)).toEqual({ kind: 'saved', merged: false, keys: ['title'] })
  })

  it('does not report a title queued during a save as written by it', async () => {
    let saver
    const result = setup('A\n', [
      () => {
        saver.setProperty('title', 'X')
        return saved('B\n')
      },
      saved('B\n'),
    ])
    saver = result.saver
    result.editor.body = 'B\n'
    await saver.flush()
    expect(result.statuses.at(-1).keys).toEqual([])
    await saver.flush()
    expect(result.statuses.at(-1).keys).toEqual(['title'])
  })

  it('adopts the normalized frontmatter after a save, so the note settles', async () => {
    const crlf = '---\r\ntitle: T\r\n---\r\n'
    const { editor, calls, saver } = setup('A\n', [saved('B\n')], {
      base: { frontmatter: crlf, body: 'A\n', review: '', properties: { title: 'T' } },
    })
    editor.body = 'B\n'
    await saver.flush()
    await saver.flush()
    expect(calls).toHaveLength(1)
  })

  it('keeps a property changed while its edit was being applied', async () => {
    let saver
    const editFrontmatter = async (frontmatter, edits) => {
      // The user picks another status while the first edit is applied.
      if (edits[0][1] === 'review') saver.setProperty('status', 'done')
      return fakeEdit(frontmatter, edits)
    }
    // Each save stores the frontmatter it was sent.
    const store = (body, frontmatter) => saved(body, false, frontmatter)
    const setupResult = setup('A\n', [store, store], { editFrontmatter })
    saver = setupResult.saver
    saver.setProperty('status', 'review')
    await saver.flush()
    await saver.flush()
    expect(setupResult.calls.map((call) => call.frontmatter)).toEqual([
      '---\ntitle: T\nstatus: review\n---\n',
      '---\ntitle: T\nstatus: review\nstatus: done\n---\n',
    ])
  })

  it('shows the properties on disk after a conflict; the saved edits are in the copy', async () => {
    const theirs = '---\ntitle: Theirs\n---\n'
    const conflict = {
      status: 'conflict',
      note: { ...parts('A\n', theirs), properties: { title: 'Theirs' } },
      copy: 'a.conflict-d.md',
    }
    const { editor, calls, saver } = setup('A\n', [conflict])
    saver.setProperty('title', 'Mine')
    await saver.flush()
    expect(editor.shown.properties).toEqual({ title: 'Theirs' })
    await saver.flush()
    expect(calls).toHaveLength(1)
  })

  it('keeps an edit made during a conflicting save and applies it to the disk note', async () => {
    const theirs = '---\ntitle: Theirs\n---\n'
    let saver
    const result = setup('A\n', [
      () => {
        saver.setProperty('status', 'done')
        return {
          status: 'conflict',
          note: { ...parts('A\n', theirs), properties: { title: 'Theirs' } },
          copy: 'a.conflict-d.md',
        }
      },
      saved('A\n'),
    ])
    saver = result.saver
    saver.setProperty('title', 'Mine')
    await saver.flush()
    expect(result.editor.shown.properties).toEqual({ title: 'Theirs', status: 'done' })
    expect(result.calls.map((call) => call.frontmatter)).toEqual([
      '---\ntitle: T\ntitle: Mine\n---\n',
      '---\ntitle: Theirs\nstatus: done\n---\n',
    ])
  })
})

describe('NoteSaver restores', () => {
  it('reports unsaved work until a save succeeds', async () => {
    const { editor, saver } = setup('A\n', [new Error('disk full'), saved('AB\n')])
    expect(saver.hasUnsaved).toBe(false)
    editor.body = 'AB\n'
    expect(saver.hasUnsaved).toBe(true)
    await saver.flush()
    expect(saver.hasUnsaved).toBe(true)
    await saver.flush()
    expect(saver.hasUnsaved).toBe(false)
    expect(saver.base.body).toBe('AB\n')
  })

  it('counts a queued property edit as unsaved', () => {
    const { saver } = setup('A\n', [])
    saver.setProperty('status', 'done')
    expect(saver.hasUnsaved).toBe(true)
  })

  it('shows a restored note and saves later edits over it', async () => {
    const restored = parts('Old\n', '---\ntitle: Old\n---\n')
    const { editor, calls, saver } = setup('A\n', [saved('Old!\n', false, restored.frontmatter)])
    saver.replaceWith(restored)
    expect(editor.body).toBe('Old\n')
    expect(editor.shown).toBe(restored)
    expect(saver.hasUnsaved).toBe(false)
    editor.body = 'Old!\n'
    await saver.flush()
    expect(calls).toEqual([{ base: 'Old\n', frontmatter: restored.frontmatter, body: 'Old!\n' }])
  })

  it('saves again once a deleted note is restored', async () => {
    const { editor, calls, saver } = setup('A\n', [
      { status: 'deleted', copy: 'a.conflict-d.md' },
      saved('Back!\n'),
    ])
    editor.body = 'AB\n'
    await saver.flush()
    saver.replaceWith(parts('Back\n'))
    editor.body = 'Back!\n'
    await saver.flush()
    expect(calls.map((call) => call.body)).toEqual(['AB\n', 'Back!\n'])
  })

  it('cancels a save that was waiting for the typing pause', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [])
    editor.body = 'AB\n'
    saver.schedule()
    editor.body = 'Old\n'
    saver.replaceWith(parts('Old\n'))
    await vi.advanceTimersByTimeAsync(1000)
    expect(calls).toEqual([])
  })
})

describe('NoteSaver outside edits', () => {
  const onDisk = (body, rev) => ({ ...parts(body), rev })

  it('shows a note another app changed when nothing waits to save', () => {
    const { editor, saver } = setup('A\n', [], { base: onDisk('A\n', 'r1') })
    expect(saver.adoptExternal(onDisk('A\n', 'r1'))).toBe(false)
    expect(saver.adoptExternal(onDisk('From vim\n', 'r2'))).toBe(true)
    expect(editor.body).toBe('From vim\n')
    expect(saver.base.rev).toBe('r2')
  })

  it('leaves the change to the next save’s merge while edits wait', async () => {
    const { editor, saver } = setup('A\n', [saved('AB\n')], { base: onDisk('A\n', 'r1') })
    editor.body = 'AB\n'
    expect(saver.adoptExternal(onDisk('From vim\n', 'r2'))).toBe(false)
    expect(editor.body).toBe('AB\n')

    // A save in flight counts too: its answer may already hold the change.
    const flushing = saver.flush()
    expect(saver.adoptExternal(onDisk('From vim\n', 'r2'))).toBe(false)
    await flushing
  })

  it('counts Markdown the editor spells differently as no edit', () => {
    // Another app wrote `*` bullets; the editor shows them as `-`.
    const { editor, saver } = setup('- a\n', [], { base: onDisk('* a\n', 'r1') })
    expect(saver.hasUnsaved).toBe(false)
    expect(saver.adoptExternal(onDisk('* a\n* b\n', 'r2'))).toBe(true)
    editor.body = '- a\n- b\n- c\n'
    expect(saver.hasUnsaved).toBe(true)
  })

  it('names the save running, until it settles', async () => {
    const { editor, saver } = setup('A\n', [saved('AB\n')])
    expect(saver.running).toBe(null)
    editor.body = 'AB\n'
    const flushing = saver.flush()
    expect(saver.running).toBeInstanceOf(Promise)
    await flushing
    expect(saver.running).toBe(null)
  })

  it('never shows a change once the note was deleted under it', async () => {
    const { editor, saver } = setup('A\n', [{ status: 'deleted', copy: 'a.conflict-d.md' }], {
      base: onDisk('A\n', 'r1'),
    })
    editor.body = 'AB\n'
    await saver.flush()
    expect(saver.adoptExternal(onDisk('Back\n', 'r3'))).toBe(false)
  })
})

describe('NoteSaver close', () => {
  it('saves nothing once closed, even edits made inside a write', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [])
    await saver.exclusive(async (base) => {
      editor.body = 'AB\n'
      saver.close()
      return base
    })
    saver.schedule()
    await vi.advanceTimersByTimeAsync(1000)
    await saver.flush()
    expect(calls).toEqual([])
    expect(saver.hasUnsaved).toBe(false)
  })
})

describe('NoteSaver exclusive writes', () => {
  it('saves waiting edits first, then starts the write from what was saved', async () => {
    const { editor, calls, saver } = setup('A\n', [saved('AB\n')])
    editor.body = 'AB\n'
    let seen
    await saver.exclusive(async (base) => {
      seen = base.body
      editor.body = 'AB\nEmbed\n'
      return parts('AB\nEmbed\n')
    })
    expect(calls.map((call) => call.body)).toEqual(['AB\n'])
    expect(seen).toBe('AB\n')
    expect(saver.base.body).toBe('AB\nEmbed\n')
    expect(saver.hasUnsaved).toBe(false)
  })

  it('holds saves while writing, then saves edits made meanwhile over the new note', async () => {
    vi.useFakeTimers()
    const { editor, calls, saver } = setup('A\n', [saved('AB\nEmbed\n')])
    let finish
    const writing = saver.exclusive(
      () =>
        new Promise((resolve) => {
          finish = resolve
        }),
    )
    editor.body = 'AB\n'
    saver.schedule()
    await vi.advanceTimersByTimeAsync(1000)
    expect(calls).toEqual([])
    editor.body = 'AB\nEmbed\n'
    finish(parts('A\nEmbed\n'))
    await writing
    await vi.advanceTimersByTimeAsync(800)
    expect(calls).toEqual([{ base: 'A\nEmbed\n', frontmatter: FRONTMATTER, body: 'AB\nEmbed\n' }])
  })

  it('refuses to write over edits that could not be saved', async () => {
    const { editor, saver } = setup('A\n', [new Error('disk full')])
    editor.body = 'AB\n'
    const write = vi.fn()
    await expect(saver.exclusive(write)).rejects.toMatchObject({ code: 'UNSAVED_EDITS' })
    expect(write).not.toHaveBeenCalled()
  })

  it('lets a failed write leave later saves working', async () => {
    const { editor, calls, saver } = setup('A\n', [saved('AB\n')])
    await expect(saver.exclusive(async () => Promise.reject(new Error('no')))).rejects.toThrow()
    editor.body = 'AB\n'
    await saver.flush()
    expect(calls.map((call) => call.body)).toEqual(['AB\n'])
  })
})
