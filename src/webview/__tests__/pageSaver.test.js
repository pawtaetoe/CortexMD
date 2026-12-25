import { describe, expect, it, vi } from 'vitest'
import { LinkError } from '../linkApi.js'
import { PageSaver } from '../pageSaver.js'

const REVIEW = '<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n'
const LOADED = { text: `---\ntitle: Plan\n---\nOne.\n\n${REVIEW}`, rev: 'r1' }

// `mine` with others' change from `base` to `theirs` around it, as a server or editor merges
// text added at the end; null when the change isn't one this can place.
function mergedText(base, theirs, mine) {
  const at = theirs.indexOf(base)
  if (at < 0 || !mine.startsWith(base.trimEnd())) return null
  return theirs.slice(0, at) + mine + theirs.slice(at + base.length)
}

// A saver over an editor whose body is `editor.body`.
function saverFor(savePage, loaded = LOADED) {
  const editor = { body: 'One.\n' }
  const events = { states: [], merged: [], replaced: [], unsaved: [], stored: [], lost: [] }
  vi.stubGlobal('window', new EventTarget())
  const saver = new PageSaver({
    api: { savePage },
    path: 'plan.md',
    loaded,
    currentBody: () => editor.body,
    onChange: (state) => events.states.push(state.kind),
    onMerge: (base, note) => {
      const merged = mergedText(base, note.body, editor.body)
      if (merged === null) return false
      events.merged.push(merged)
      editor.body = merged
      return true
    },
    onReplace: (note) => {
      events.replaced.push(note.body)
      editor.body = note.body
    },
    onUnsaved: (kept) => events.unsaved.push(kept),
    onStored: (body) => events.stored.push(body),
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
    expect(events.stored).toEqual(['One and two.\n'])
    expect(saver.rev).toBe('r2')
    expect(saver.hasUnsaved).toBe(false)
  })

  it('shows the merged text when others’ edits came in with the save', async () => {
    const savePage = vi.fn(async () => ({ text: 'Zero.\nOne and two.\n', rev: 'r3' }))
    const { saver, editor, events } = saverFor(savePage, { text: 'One.\n', rev: 'r1' })
    editor.body = 'One and two.\n'
    await saver.flush()
    expect(events.merged).toEqual(['Zero.\nOne and two.\n'])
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
    expect(events.merged).toEqual(['One and two.\n'])
    expect(saver.fileWith('One and two.\n')).toBe(text)
    expect(saver.hasUnsaved).toBe(false)
  })

  // A page's first save adds its id, so its answer always differs from what was sent.
  it.each([
    ['the page got its id', '---\nid: a1\n---\n', ''],
    ['another person’s edit came in', '', 'Zero.\n'],
    ['both came in', '---\nid: a1\n---\n', 'Zero.\n'],
  ])('stores typing during a save once when %s', async (_, frontmatter, added) => {
    const { saver, editor, events } = saverFor(null, { text: 'One.\n', rev: 'r1' })
    saver.api.savePage = vi.fn(async (_path, text, rev) => {
      if (rev !== 'r1') return { text, rev: 'r3' }
      editor.body = 'One.\nHello\n'
      return { text: `${frontmatter}${added}${text}`, rev: 'r2' }
    })
    editor.body = 'One.\nHel\n'
    await saver.flush()
    // The second save starts from the first one's answer, which already holds `Hel`.
    expect(saver.api.savePage.mock.calls.map(([, text, rev]) => [text, rev])).toEqual([
      ['One.\nHel\n', 'r1'],
      [`${frontmatter}${added}One.\nHello\n`, 'r2'],
    ])
    expect(events.replaced).toEqual([])
    expect(editor.body).toBe(`${added}One.\nHello\n`)
    expect(saver.hasUnsaved).toBe(false)
  })

  it('hands back what was typed when a save’s answer changed the same words', async () => {
    const { saver, editor, events } = saverFor(null, { text: 'One.\n', rev: 'r1' })
    const states = []
    saver.onChange = (state) => states.push(state)
    saver.api.savePage = vi.fn(async () => {
      editor.body = 'Two, mine.\n'
      return { text: 'Theirs.\n', rev: 'r2' }
    })
    editor.body = 'Two.\n'
    await saver.flush()
    expect(saver.api.savePage).toHaveBeenCalledTimes(1)
    expect(events.replaced).toEqual(['Theirs.\n'])
    expect(states.at(-1)).toEqual({ kind: 'conflict', mine: 'Two, mine.\n' })
    expect(saver.hasUnsaved).toBe(false)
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

  it('hands back what was typed while a save that conflicts was on its way', async () => {
    const { saver, editor } = saverFor(null, { text: 'One.\n', rev: 'r1' })
    const states = []
    saver.onChange = (state) => states.push(state)
    saver.api.savePage = async () => {
      editor.body = 'Mine, longer.\n'
      throw new LinkError(409, { code: 'CONFLICT', text: 'Theirs.\n', rev: 'r5' })
    }
    editor.body = 'Mine.\n'
    await saver.flush()
    expect(editor.body).toBe('Theirs.\n')
    expect(states.at(-1)).toEqual({ kind: 'conflict', mine: 'Mine, longer.\n' })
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

  it('tries again by itself, ever later, while the server is busy', async () => {
    vi.useFakeTimers()
    const savePage = vi.fn().mockRejectedValue(new LinkError(429))
    const { saver, editor, events } = saverFor(savePage, { text: 'One.\n', rev: 'r1' })
    editor.body = 'Two.\n'
    await saver.flush()
    expect(events.states).toEqual(['saving', 'waiting'])
    await vi.advanceTimersByTimeAsync(1900)
    // Typing keeps the wait as it is.
    editor.body = 'Two, longer.\n'
    saver.schedule()
    await vi.advanceTimersByTimeAsync(99)
    expect(savePage).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(savePage).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(3999)
    expect(savePage).toHaveBeenCalledTimes(2)
    savePage.mockImplementation(async (_path, text) => ({ text, rev: 'r2' }))
    await vi.advanceTimersByTimeAsync(1)
    expect(savePage).toHaveBeenLastCalledWith('plan.md', 'Two, longer.\n', 'r1', 'Bob')
    expect(events.states.at(-1)).toBe('saved')
    expect(saver.hasUnsaved).toBe(false)
    vi.useRealTimers()
  })

  it('waits as long when typing goes on while the busy server answers', async () => {
    vi.useFakeTimers()
    let refuse
    const savePage = vi.fn(() => new Promise((_resolve, reject) => (refuse = reject)))
    const { saver, editor } = saverFor(savePage)
    editor.body = 'Two.\n'
    saver.flush()
    editor.body = 'Two, longer.\n'
    saver.schedule()
    refuse(new LinkError(429))
    await vi.advanceTimersByTimeAsync(1999)
    expect(savePage).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(savePage).toHaveBeenCalledTimes(2)
    refuse(new LinkError(429))
    await vi.advanceTimersByTimeAsync(3999)
    expect(savePage).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(1)
    expect(savePage).toHaveBeenCalledTimes(3)
    vi.useRealTimers()
  })

  it('asks before leaving while text waits to be saved, its page closed or not', async () => {
    vi.useFakeTimers()
    const asks = () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
    const savePage = vi.fn().mockRejectedValue(new LinkError(429))
    const { saver, editor } = saverFor(savePage)
    expect(asks()).toBe(false)
    editor.body = 'Two.\n'
    expect(asks()).toBe(true)
    await saver.close()
    expect(asks()).toBe(true)
    savePage.mockImplementation(async (_path, text) => ({ text, rev: 'r2' }))
    await vi.advanceTimersByTimeAsync(2000)
    expect(asks()).toBe(false)
    // Nothing of a closed page asks any more.
    editor.body = 'Three.\n'
    expect(asks()).toBe(false)
    vi.useRealTimers()
  })

  it.each([
    ['failed', new TypeError('offline')],
    ['conflict', new LinkError(409, { code: 'CONFLICT', text: 'Theirs.\n', rev: 'r5' })],
  ])('hands back a closed page’s text when its retry %s', async (reason, error) => {
    vi.useFakeTimers()
    const savePage = vi.fn().mockRejectedValueOnce(new LinkError(429)).mockRejectedValue(error)
    const { saver, editor, events } = saverFor(savePage)
    editor.body = 'Mine.\n'
    await saver.close()
    expect(events.unsaved).toEqual([])
    await vi.advanceTimersByTimeAsync(2000)
    expect(events.unsaved).toEqual([{ mine: 'Mine.\n', reason }])
    vi.useRealTimers()
  })

  it('is saved again once what failed to save is taken back', async () => {
    const savePage = vi.fn().mockRejectedValue(new LinkError(400, { code: 'PATH_INVALID' }))
    const { saver, editor, events } = saverFor(savePage)
    editor.body = 'Two.\n'
    await saver.flush()
    editor.body = 'One.\n'
    await saver.flush()
    expect(savePage).toHaveBeenCalledTimes(1)
    expect(events.states).toEqual(['saving', 'error', 'saved'])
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
