import { afterEach, describe, expect, it, vi } from 'vitest'
import { NoteSaver } from '../noteSaver.js'

const parts = (body) => ({ frontmatter: '---\ntitle: T\n---\n', body, review: '' })

// An editor stand-in plus a saver whose `save` answers from `responses` in order.
function setup(loaded, responses) {
  const editor = { body: loaded }
  const calls = []
  const reports = []
  const saver = new NoteSaver({
    base: parts(loaded),
    save: async (base, body) => {
      calls.push({ base: base.body, body })
      const next = responses.shift()
      if (next instanceof Error) throw next
      return typeof next === 'function' ? next(body) : next
    },
    currentBody: () => editor.body,
    applyBody: (body) => {
      editor.body = body
    },
    report: (status) => reports.push(status.kind),
    delayMs: 800,
  })
  return { editor, calls, reports, saver }
}

const saved = (body, merged = false) => ({ status: 'saved', note: parts(body), merged })

afterEach(() => {
  vi.useRealTimers()
})

describe('NoteSaver', () => {
  it('does not save a body that was never edited', async () => {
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
    expect(calls).toEqual([{ base: 'A\n', body: 'AB\n' }])
  })

  it('uses the saved note as the next base', async () => {
    const { editor, calls, saver } = setup('A\n', [saved('AB\n'), saved('ABC\n')])
    editor.body = 'AB\n'
    await saver.flush()
    editor.body = 'ABC\n'
    await saver.flush()
    expect(calls[1]).toEqual({ base: 'AB\n', body: 'ABC\n' })
  })

  it('shows a clean merge when the editor has not moved on', async () => {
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
    expect(calls).toEqual([
      { base: 'A\n', body: 'AB\n' },
      { base: 'A\n', body: 'ABC\n' },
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
    expect(calls[1]).toEqual({ base: 'AB\n', body: 'ABC\n' })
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
})
