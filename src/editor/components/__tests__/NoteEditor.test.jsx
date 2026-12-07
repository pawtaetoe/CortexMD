// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { toggleFold } from '../../extensions/headingFolds.js'
import {
  acceptReview,
  compareNotes,
  dismissReview,
  keepCopy,
  keepTheirs,
  linkedFrom,
  readNote,
  replyReview,
  saveNote,
} from '../../../vault/vault.js'
import { NoteEditor } from '../NoteEditor.jsx'

vi.mock('../../../vault/vault.js', async (importOriginal) => ({
  ...(await importOriginal()),
  linkedFrom: vi.fn(async () => []),
  saveNote: vi.fn(),
  readNote: vi.fn(),
  compareNotes: vi.fn(),
  keepCopy: vi.fn(),
  keepTheirs: vi.fn(async () => {}),
  acceptReview: vi.fn(),
  dismissReview: vi.fn(),
  replyReview: vi.fn(),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout; focusing the text scrolls the caret into view.
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE

let root, container

async function mount({ body = '> [!INFO]\n> Body\n', ...props } = {}) {
  await act(async () =>
    root.render(
      <NoteEditor
        path="plan.md"
        title="Plan"
        initialNote={{ body, properties: {}, rev: 'r1' }}
        onHistoryOpenChange={() => {}}
        onOpen={() => {}}
        onTitleSaved={() => {}}
        onNoteCreated={() => {}}
        titles={new Map([['plan.md', 'Plan']])}
        icons={new Map()}
        onPageMenu={() => {}}
        {...props}
      />,
    ),
  )
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

// jsdom has no layout: the editor's bottom edge is at 0 unless stubbed.
const press = (target, clientY = 40) =>
  act(() => {
    target.dispatchEvent(
      new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0, clientY }),
    )
  })

const body = () => container.querySelector('.note-content')
const lastBlock = () => body().lastElementChild

describe('NoteEditor, a press below the text', () => {
  beforeEach(() => mount())

  // The space that fills the pane under a short note, and the article's own padding.
  it.each([
    ['the pane below the note', () => container.querySelector('article').parentElement],
    ['the article', () => container.querySelector('article')],
  ])('on %s starts a new line at the end', (_name, target) => {
    const blocks = body().childElementCount
    press(target())
    expect(body().childElementCount).toBe(blocks + 1)
    expect(lastBlock().tagName).toBe('P')
    expect(lastBlock().textContent).toBe('')
    expect(body().contains(document.activeElement)).toBe(true)
  })

  it('on something in the article does nothing', () => {
    const blocks = body().childElementCount
    const title = container.querySelector('article :is(input, textarea)')
    press(title)
    expect(body().childElementCount).toBe(blocks)
  })
})

describe('NoteEditor, a press below the text with Linked from entries', () => {
  beforeEach(async () => {
    linkedFrom.mockResolvedValue([{ path: 'zeta.md', title: 'Zeta', snippet: 'See [[plan]]' }])
    await mount({ body: 'Intro\n' })
    // The text ends at 100px; the section sits from 120px to 200px under it.
    body().getBoundingClientRect = () => ({ top: 60, bottom: 100 })
    section().getBoundingClientRect = () => ({ top: 120, bottom: 200 })
  })

  const section = () => container.querySelector('section[aria-label="Linked from"]')
  const doc = () => body().editor.state.doc

  // Beside the section on the article's padding, and below it.
  it.each([
    ['beside the section', 150],
    ['below the section', 260],
  ])('%s adds an empty line at the end of the note’s text', (_name, clientY) => {
    press(container.querySelector('article'), clientY)
    expect(doc().childCount).toBe(2)
    expect(doc().firstChild.textContent).toBe('Intro')
    expect(doc().lastChild.type.name).toBe('paragraph')
    expect(doc().lastChild.content.size).toBe(0)
    expect(body().editor.state.selection.from).toBe(doc().content.size - 1)
    expect(section().querySelectorAll('li')).toHaveLength(1)
  })

  it('beside the text adds nothing', () => {
    press(container.querySelector('article'), 80)
    expect(doc().childCount).toBe(1)
    expect(doc().textContent).toBe('Intro')
  })

  it('on the section or an entry adds nothing', () => {
    press(section())
    press(section().querySelector('li button'))
    expect(body().childElementCount).toBe(1)
    expect(body().textContent).toBe('Intro')
  })
})

describe('NoteEditor, opened from Linked from', () => {
  const BODY = 'Intro\n\nSee [[plan]] here\n\nMore\n\nAgain [[Plan]]\n'
  const selection = () => body().editor.state.selection.from
  const glowing = () => [...body().querySelectorAll('.link-flash')].map((el) => el.textContent)

  it('puts the cursor at the link, its block glowing', async () => {
    await mount({ path: 'zeta.md', body: BODY, focus: { link: 'plan.md', snippet: 'See' } })
    // "Intro" fills 0–7; "See " runs 8–12.
    expect(selection()).toBe(12)
    expect(body().contains(document.activeElement)).toBe(true)
    expect(glowing()).toHaveLength(1)
  })

  it('moves to the link again when asked while open', async () => {
    const focus = { link: 'plan.md', snippet: 'See [[plan]] here' }
    await mount({ path: 'zeta.md', body: BODY, focus })
    // The cursor wandered off to the end.
    act(() => body().editor.commands.focus('end'))
    await mount({ path: 'zeta.md', body: BODY, focus: { ...focus } })
    expect(selection()).toBe(12)
  })
})

describe('NoteEditor, a conflict copy', () => {
  const COPY = 'plan.conflict-me.md'
  const parts = (body, rev) => ({ frontmatter: '', body, review: '', properties: {}, rev })
  const THEIRS = parts('Theirs\n', 'r2')
  const MINE = parts('Mine\n', 'c1')
  let saverRef, onCopyBinned, onTitleSaved

  const button = (label) =>
    [...container.querySelectorAll('button')].find((b) => b.textContent === label)
  const dialog = () => container.querySelector('[role="dialog"]')
  const settle = () => act(async () => {})

  // Typing saves into a conflict: sync changed the note to `THEIRS` meanwhile.
  async function conflict(result = { status: 'conflict', note: THEIRS, copy: COPY }) {
    saverRef = { current: null }
    onCopyBinned = vi.fn()
    onTitleSaved = vi.fn()
    saveNote.mockResolvedValue(result)
    readNote.mockImplementation(async (path) => (path === COPY ? MINE : THEIRS))
    compareNotes.mockResolvedValue([
      [
        { kind: 'removed', text: 'Theirs' },
        { kind: 'added', text: 'Mine' },
      ],
    ])
    await mount({ body: 'Base\n', saverRef, onCopyBinned, onTitleSaved })
    act(() => body().editor.commands.insertContent('typed '))
    await act(() => saverRef.current.saver.flush())
  }

  async function openCompare() {
    await conflict()
    act(() => button('Compare').click())
    await settle()
  }

  it('compares the note with the copy, as each is on disk', async () => {
    await openCompare()
    expect(compareNotes).toHaveBeenCalledExactlyOnceWith('plan.md', COPY)
    expect(dialog().textContent).toContain('Theirs: Theirs')
    expect(dialog().textContent).toContain('Yours: Mine')
  })

  it('Keep mine writes the copy over the note and shows it, reloading the list once', async () => {
    keepCopy.mockResolvedValue(parts('Mine\n', 'r3'))
    await openCompare()
    act(() => button('Keep mine').click())
    await settle()
    expect(keepCopy).toHaveBeenCalledExactlyOnceWith('plan.md', THEIRS, COPY, MINE)
    expect(keepTheirs).not.toHaveBeenCalled()
    expect(body().textContent).toBe('Mine')
    expect(onCopyBinned).toHaveBeenCalledExactlyOnceWith(COPY)
    expect(onTitleSaved).not.toHaveBeenCalled()
    expect(dialog()).toBeNull()
    expect(button('Compare')).toBeUndefined()
  })

  it('Keep theirs moves only the copy to the Bin, against both as compared', async () => {
    await openCompare()
    act(() => button('Keep theirs').click())
    await settle()
    expect(keepTheirs).toHaveBeenCalledExactlyOnceWith('plan.md', THEIRS, COPY, MINE)
    expect(keepCopy).not.toHaveBeenCalled()
    expect(body().textContent).toBe('Theirs')
    expect(onCopyBinned).toHaveBeenCalledExactlyOnceWith(COPY)
    expect(dialog()).toBeNull()
    expect(button('Compare')).toBeUndefined()
  })

  it.each([
    ['Keep mine', keepCopy],
    ['Keep theirs', keepTheirs],
  ])('shows the newer note and compares again when it changed before %s', async (label, keep) => {
    keep.mockRejectedValue({ code: 'STALE_REV', message: 'stale' })
    await openCompare()
    const NEWER = parts('Newer\n', 'r4')
    readNote.mockImplementation(async (path) => (path === COPY ? MINE : NEWER))
    const compares = compareNotes.mock.calls.length
    act(() => button(label).click())
    await settle()
    expect(body().textContent).toBe('Newer')
    expect(onCopyBinned).not.toHaveBeenCalled()
    expect(dialog().querySelector('[role="alert"]').textContent).toMatch(/nothing was changed/)
    expect(compareNotes.mock.calls.length).toBe(compares + 1)
    // The next keep checks against the note as now shown.
    keep.mockClear()
    act(() => button(label).click())
    await settle()
    expect(keep.mock.calls[0][1]).toEqual(NEWER)
  })

  it('closes keeping both', async () => {
    await openCompare()
    act(() => container.querySelector('[aria-label="Close compare"]').click())
    expect(dialog()).toBeNull()
    expect(keepTheirs).not.toHaveBeenCalled()
    expect(keepCopy).not.toHaveBeenCalled()
    expect(button('Compare')).toBeDefined()
  })

  it('offers no Compare after a delete, as there is no note to compare with', async () => {
    await conflict({ status: 'deleted', copy: COPY })
    expect(button('Open copy')).toBeDefined()
    expect(button('Compare')).toBeUndefined()
  })
})

describe('NoteEditor, a conflict copy found later', () => {
  const COPY = 'plan.conflict-other.md'
  const MINE = { frontmatter: '', body: 'Mine\n', review: '', properties: {}, rev: 'c1' }
  const BASE = { body: 'Base\n', properties: {}, rev: 'r1' }

  const button = (label) =>
    [...container.querySelectorAll('button')].find((b) => b.textContent === label)
  const dialog = () => container.querySelector('[role="dialog"]')
  const notice = () => container.querySelector('article [role="status"].mb-6')
  const settle = () => act(async () => {})

  beforeEach(() => {
    readNote.mockResolvedValue(MINE)
    compareNotes.mockResolvedValue([[{ kind: 'added', text: 'Mine' }]])
    // A test above leaves it refusing.
    keepTheirs.mockResolvedValue()
  })

  it('opens Compare when asked, and Keep theirs bins the copy against both as compared', async () => {
    const onCopyBinned = vi.fn()
    await mount({ initialNote: BASE, compareRequest: { copy: COPY }, onCopyBinned })
    await settle()
    expect(compareNotes).toHaveBeenCalledExactlyOnceWith('plan.md', COPY)
    expect(dialog().textContent).toContain('Yours: Mine')
    act(() => button('Keep theirs').click())
    await settle()
    expect(keepTheirs).toHaveBeenCalledExactlyOnceWith('plan.md', BASE, COPY, MINE)
    expect(onCopyBinned).toHaveBeenCalledExactlyOnceWith(COPY)
    expect(dialog()).toBeNull()
  })

  it('opens Compare again for each new request, not on other renders', async () => {
    const request = { copy: COPY }
    await mount({ initialNote: BASE, compareRequest: request })
    act(() => container.querySelector('[aria-label="Close compare"]').click())
    await mount({ initialNote: BASE, compareRequest: request })
    expect(dialog()).toBeNull()
    await mount({ initialNote: BASE, compareRequest: { copy: COPY } })
    expect(dialog()).not.toBeNull()
  })

  it('says on the copy which page it was kept from, offering Compare', async () => {
    const onCompareCopy = vi.fn()
    await mount({ path: COPY, copyOf: { original: 'plan.md' }, onCompareCopy })
    expect(notice().textContent).toContain('A copy of “Plan”, kept when edits to it overlapped.')
    act(() => button('Compare').click())
    expect(onCompareCopy).toHaveBeenCalledOnce()
  })

  it('offers no Compare on a copy with no page beside it, or in a read-only vault', async () => {
    await mount({ path: COPY, copyOf: { original: null }, onCompareCopy: vi.fn() })
    expect(notice().textContent).toContain('The page it was kept from isn’t beside it anymore.')
    expect(button('Compare')).toBeUndefined()
    await mount({ path: COPY, copyOf: { original: 'plan.md' }, readOnly: true })
    expect(notice().textContent).toContain('A copy of “Plan”')
    expect(button('Compare')).toBeUndefined()
  })

  it('shows no copy notice on other pages', async () => {
    await mount()
    expect(notice()).toBeNull()
  })
})

describe('NoteEditor, agent review', () => {
  const BODY = 'Keep <mark data-c="c1">this</mark> and <mark data-c="c2">that</mark>.\n'
  const CARDS = [
    {
      id: 'c1',
      title: '“this”',
      mode: 'suggest',
      comment: 'Sharper.',
      suggestion: { old: 'this', new: 'these' },
      replies: [],
    },
    {
      id: 'c2',
      title: '“that”',
      mode: 'comment_only',
      comment: 'Why?',
      suggestion: null,
      replies: [],
    },
  ]
  const withReviews = (body, reviews, rev) => ({
    frontmatter: '',
    body,
    review: '',
    properties: {},
    rev,
    reviews,
  })

  const drawer = () => container.querySelector('[role="dialog"][aria-labelledby="review-heading"]')
  const card = (id) => container.querySelector(`[data-review-card="${id}"]`)
  const button = (within, label) =>
    [...within.querySelectorAll('button')].find((b) => b.textContent === label)
  const settle = () => act(async () => {})
  const clickPassage = (id) =>
    act(() => {
      const view = body().editor.view
      const pos = view.posAtDOM(container.querySelector(`mark[data-c="${id}"]`), 0) + 1
      view.someProp('handleClick', (f) => f(view, pos, new MouseEvent('click')))
    })

  beforeEach(() => {
    // jsdom has no layout, so scrolling is a no-op.
    Element.prototype.scrollIntoView = () => {}
    window.scrollBy = () => {}
    window.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} })
  })

  it('shows a passage’s card when it is clicked, and closes back to the text', async () => {
    await mount({ initialNote: withReviews(BODY, CARDS, 'r1') })
    expect(drawer()).toBeNull()
    const comments = () => container.querySelector('[aria-label="2 open comments"]')
    expect(comments().title).toBe('Show review comments')
    clickPassage('c2')
    expect(document.activeElement).toBe(card('c2'))
    expect(card('c1').textContent).toContain('Sharper.')
    // The drawer covers the button, so its tooltip goes.
    expect(comments().hasAttribute('title')).toBe(false)
    act(() => container.querySelector('[aria-label="Close review"]').click())
    expect(drawer()).toBeNull()
    // The editor focuses on the next frame.
    await act(() => new Promise(requestAnimationFrame))
    expect(body().contains(document.activeElement)).toBe(true)
    expect(body().editor.state.selection.empty).toBe(true)
  })

  it('accepts a change from the saved note and moves on to the next card', async () => {
    acceptReview.mockResolvedValue(
      withReviews('Keep these and <mark data-c="c2">that</mark>.\n', [CARDS[1]], 'r2'),
    )
    await mount({ initialNote: withReviews(BODY, CARDS, 'r1') })
    clickPassage('c1')
    act(() => button(card('c1'), 'Accept Change').click())
    await settle()
    expect(acceptReview).toHaveBeenCalledExactlyOnceWith('plan.md', 'r1', 'c1')
    expect(body().textContent).toContain('Keep these and that')
    expect(card('c1')).toBeNull()
    expect(document.activeElement).toBe(card('c2'))
  })

  it('closes after dismissing the last comment', async () => {
    dismissReview.mockResolvedValue(withReviews('Keep this.\n', [], 'r2'))
    await mount({
      initialNote: withReviews('Keep <mark data-c="c2">this</mark>.\n', [CARDS[1]], 'r1'),
    })
    clickPassage('c2')
    act(() => button(card('c2'), 'Dismiss').click())
    await settle()
    expect(dismissReview).toHaveBeenCalledExactlyOnceWith('plan.md', 'r1', 'c2')
    expect(drawer()).toBeNull()
    expect(body().querySelector('mark')).toBeNull()
    // No selection is left behind for the formatting toolbar.
    expect(body().editor.state.selection.empty).toBe(true)
  })

  it('sends a reply against the note as saved', async () => {
    const replied = { ...CARDS[1], replies: ['Because.'] }
    replyReview.mockResolvedValue(withReviews(BODY, [CARDS[0], replied], 'r2'))
    await mount({ initialNote: withReviews(BODY, CARDS, 'r1') })
    clickPassage('c2')
    const input = card('c2').querySelector('input')
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(
        input,
        'Because.',
      )
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    act(() => button(card('c2'), 'Reply').click())
    await settle()
    expect(replyReview).toHaveBeenCalledExactlyOnceWith('plan.md', 'r1', 'c2', 'Because.')
    expect(card('c2').textContent).toContain('You: Because.')
  })

  it('shows the newer note when it changed under an accept', async () => {
    acceptReview.mockRejectedValue({ code: 'STALE_REV', message: 'stale' })
    readNote.mockResolvedValue(withReviews('Rewritten.\n', [], 'r5'))
    await mount({ initialNote: withReviews(BODY, CARDS, 'r1') })
    clickPassage('c1')
    act(() => button(card('c1'), 'Accept Change').click())
    await settle()
    expect(body().textContent).toBe('Rewritten.')
    expect(drawer()).toBeNull()
  })

  // The page bar's comments button, while it can be pressed (not fading out).
  const commentsButton = () =>
    [
      ...container.querySelectorAll(
        'button[aria-label$="open comments"], button[aria-label$="open comment"]',
      ),
    ].find((each) => !each.hasAttribute('aria-hidden'))

  it('shows no comments button on a page without open comments', async () => {
    await mount({ initialNote: withReviews('Plain.\n', [], 'r1') })
    expect(commentsButton()).toBeUndefined()
    expect(container.textContent).not.toContain('💬')
  })

  it('counts the open comments before History and opens the drawer on the first', async () => {
    await mount({ initialNote: withReviews(BODY, CARDS, 'r1') })
    const shown = commentsButton()
    expect(shown.getAttribute('aria-label')).toBe('2 open comments')
    expect(shown.textContent).toBe('💬 2')
    expect(shown.nextElementSibling.textContent).toBe('History')
    act(() => shown.click())
    expect(drawer()).not.toBeNull()
    // The first in page order.
    expect(document.activeElement).toBe(card('c1'))
  })

  it('fades the button out once the last comment is dismissed', async () => {
    dismissReview.mockResolvedValue(withReviews('Keep this.\n', [], 'r2'))
    await mount({
      initialNote: withReviews('Keep <mark data-c="c2">this</mark>.\n', [CARDS[1]], 'r1'),
    })
    expect(commentsButton().getAttribute('aria-label')).toBe('1 open comment')
    act(() => commentsButton().click())
    act(() => button(card('c2'), 'Dismiss').click())
    await settle()
    // Out of reach while it fades, then gone.
    const leaving = container.querySelector('button[aria-label="1 open comment"]')
    expect(leaving.getAttribute('aria-hidden')).toBe('true')
    expect(leaving.hasAttribute('inert')).toBe(true)
    expect(leaving.className).toContain('fade-leave')
    expect(commentsButton()).toBeUndefined()
    // jsdom lacks CSS animations, so React listens for the prefixed name.
    act(() => leaving.dispatchEvent(new Event('webkitAnimationEnd', { bubbles: true })))
    expect(container.querySelector('button[aria-label="1 open comment"]')).toBeNull()
  })
})

describe('NoteEditor, fold changes', () => {
  it('pass on a pending change at once through foldsRef, and only once', async () => {
    const onFoldsChange = vi.fn()
    const foldsRef = { current: null }
    await mount({ body: '## Plan\n\nText\n', onFoldsChange, foldsRef })
    act(() => toggleFold(body().editor.view, 0))
    // Waiting out the pause, as typing in a folded heading changes its key.
    expect(onFoldsChange).not.toHaveBeenCalled()
    act(() => foldsRef.current())
    expect(onFoldsChange).toHaveBeenCalledExactlyOnceWith(['2:0:Plan'])
    act(() => root.unmount())
    root = createRoot(container)
    expect(onFoldsChange).toHaveBeenCalledOnce()
    expect(foldsRef.current).toBeNull()
  })
})
