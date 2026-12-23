import { describe, expect, it, vi } from 'vitest'
import { LinkError } from '../linkApi.js'
import { PageSaver } from '../pageSaver.js'

const REVIEW = '<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n'
const LOADED = { text: `---\ntitle: Plan\n---\nOne.\n\n${REVIEW}`, rev: 'r1' }

// A saver over an editor whose body is `editor.body`.
function saverFor(savePage, loaded = LOADED) {
  const editor = { body: 'One.\n' }
  const events = { states: [], replaced: [], lost: [] }
  const saver = new PageSaver({
    api: { savePage },
    path: 'plan.md',
    loaded,
    currentBody: () => editor.body,
    onChange: (state) => events.states.push(state.kind),
    onReplace: (note) => {
      events.replaced.push(note.body)
      editor.body = note.body
    },
    onLost: (error) => events.lost.push(error),
    displayName: () => 'Bob',
  })
  return { saver, editor, events }
}

describe('PageSaver', () => {
  it('saves nothing when nothing was typed', async () => {
    const savePage = vi.fn()
    const { saver } = saverFor(savePage)
    await saver.flush()
    expect(savePage).not.toHaveBeenCalled()
  })

  it('sends the edited body with the frontmatter and review block as loaded', async () => {
    const savePage = vi.fn(async (_path, text) => ({ text, rev: 'r2' }))
    const { saver, editor, events } = saverFor(savePage)
    editor.body = 'One and two.\n'
    await saver.flush()
    expect(savePage).toHaveBeenCalledWith(
      'plan.md',
      `---\ntitle: Plan\n---\nOne and two.\n\n${REVIEW}`,
      'r1',
      'Bob',
    )
    expect(events.states).toEqual(['saving', 'saved'])
    expect(saver.rev).toBe('r2')
    expect(saver.hasUnsaved).toBe(false)
  })

  it('shows the merged text when others’ edits came in with the save', async () => {
    const savePage = vi.fn(async () => ({ text: 'Zero.\nOne and two.\n', rev: 'r3' }))
    const { saver, editor, events } = saverFor(savePage, { text: 'One.\n', rev: 'r1' })
    editor.body = 'One and two.\n'
    await saver.flush()
    expect(events.replaced).toEqual(['Zero.\nOne and two.\n'])
    expect(saver.rev).toBe('r3')
    expect(saver.hasUnsaved).toBe(false)
  })

  it('takes the comments the server kept over the block it sent', async () => {
    const kept = REVIEW.replace('Review\n', 'Review\n\n### [c1] “One” (`mode: comment_only`)\n')
    const text = `---\ntitle: Plan\n---\nOne and two.\n\n${kept}`
    const savePage = vi.fn(async () => ({ text, rev: 'r2' }))
    const { saver, editor, events } = saverFor(savePage)
    editor.body = 'One and two.\n'
    await saver.flush()
    expect(events.states).toEqual(['saving', 'saved'])
    expect(events.replaced).toEqual(['One and two.\n\n'])
    expect(saver.fileWith('One and two.\n')).toBe(text)
    expect(saver.hasUnsaved).toBe(false)
  })

  it('merges again from the same base when typing went on during a merged save', async () => {
    const { saver, editor, events } = saverFor(null, { text: 'One.\n', rev: 'r1' })
    saver.api.savePage = vi.fn(async (_path, text, rev) => {
      if (rev === 'r1' && text === 'One and two.\n') {
        editor.body = 'One and two and three.\n'
        return { text: `Zero.\n${text}`, rev: 'r2' }
      }
      return { text: `Zero.\n${text}`, rev: 'r3' }
    })
    editor.body = 'One and two.\n'
    await saver.flush()
    // The second save still names r1, so the server merges both of this browser's edits.
    expect(saver.api.savePage.mock.calls.map((call) => call[2])).toEqual(['r1', 'r1'])
    expect(events.replaced).toEqual(['Zero.\nOne and two and three.\n'])
  })

  it('keeps the server’s text on a conflict and hands back this browser’s version', async () => {
    const conflict = new LinkError(409, { code: 'CONFLICT', text: 'Theirs.\n', rev: 'r5' })
    const states = []
    const { saver, editor, events } = saverFor(
      vi.fn(async () => Promise.reject(conflict)),
      {
        text: 'One.\n',
        rev: 'r1',
      },
    )
    saver.onChange = (state) => states.push(state)
    editor.body = 'Mine.\n'
    await saver.flush()
    expect(events.replaced).toEqual(['Theirs.\n'])
    expect(states.at(-1)).toEqual({ kind: 'conflict', mine: 'Mine.\n' })
    expect(saver.rev).toBe('r5')
    expect(saver.hasUnsaved).toBe(false)
  })

  it.each([
    ['an ended session', 401],
    ['a link that went', 404],
  ])('reports %s', async (_, status) => {
    const { saver, editor, events } = saverFor(
      vi.fn(async () => Promise.reject(new LinkError(status))),
    )
    editor.body = 'Two.\n'
    await saver.flush()
    expect(events.lost).toHaveLength(1)
    expect(events.states.at(-1)).toBe('error')
  })

  it('keeps the edits after a failed save, for a retry', async () => {
    const savePage = vi.fn().mockRejectedValueOnce(new TypeError('offline'))
    savePage.mockImplementation(async (_path, text) => ({ text, rev: 'r2' }))
    const { saver, editor, events } = saverFor(savePage, { text: 'One.\n', rev: 'r1' })
    editor.body = 'Two.\n'
    await saver.flush()
    expect(events.states.at(-1)).toBe('error')
    expect(saver.hasUnsaved).toBe(true)
    await saver.flush()
    expect(events.states.at(-1)).toBe('saved')
  })

  it('takes a page changed elsewhere only while nothing is unsaved', () => {
    const { saver, editor, events } = saverFor(vi.fn(), { text: 'One.\n', rev: 'r1' })
    expect(saver.takeIfIdle({ text: 'One, edited elsewhere.\n', rev: 'r2' })).toBe(true)
    expect(events.replaced).toEqual(['One, edited elsewhere.\n'])
    editor.body = 'Typing.\n'
    expect(saver.takeIfIdle({ text: 'Again.\n', rev: 'r3' })).toBe(false)
    expect(saver.rev).toBe('r2')
  })

  it('saves after a pause in typing', async () => {
    vi.useFakeTimers()
    const savePage = vi.fn(async (_path, text) => ({ text, rev: 'r2' }))
    const { saver, editor } = saverFor(savePage)
    editor.body = 'Two.\n'
    saver.schedule()
    saver.schedule()
    await vi.advanceTimersByTimeAsync(799)
    expect(savePage).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect(savePage).toHaveBeenCalledTimes(1)
    vi.useRealTimers()
  })
})
