// @vitest-environment jsdom
// Recorder first: react-dom must find its hook when it loads.
import '../../bench/renderScope/recorder.js'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import {
  INTERACTIONS,
  benchPages,
  mountApp,
  presencePage,
  runInteraction,
} from '../../bench/renderScope/appHarness.jsx'

// Which components each interaction renders (docs/05 §6), on the real App over a generated
// vault: an interaction renders what shows its change, never the whole window.
const PAGES = 300
// The note's text: the editor content and the controls around it.
const NOTE_TEXT = ['BlockHandle', 'TableControls', 'PureEditorContent']
// The window's other big parts.
const SIDEBAR_TREE = ['Sidebar', 'PageTree', 'TreeNode']
const WINDOW = ['App', 'TabStrip', 'NoteEditor', ...SIDEBAR_TREE]

let h

beforeEach(async () => {
  h = await mountApp(benchPages(PAGES))
})

afterEach(async () => {
  await h.unmount()
})

// The components `name` (an INTERACTIONS entry) rendered, as a Map of name to count.
async function rendered(name) {
  const interaction = INTERACTIONS.find((each) => each.name === name)
  return (await runInteraction(h, interaction)).components
}

const none = (components, names) => names.filter((name) => components.has(name))
const depth = (path) => path.split(':').at(-1).split('/').length

describe('render scope', () => {
  it('renders only the formatting toolbar on a selection change', async () => {
    const components = await rendered('Selection change (toolbar)')
    expect(components.get('FormattingToolbar')).toBe(1)
    expect(none(components, [...WINDOW, ...NOTE_TEXT])).toEqual([])
  })

  it('renders nothing around the editor on a keystroke', async () => {
    const components = await rendered('Keystroke in the editor')
    expect(none(components, [...WINDOW, ...NOTE_TEXT])).toEqual([])
  })

  it.each(['Command palette open', 'Page ⋯ menu open'])(
    'leaves the note and the sidebar alone on %s',
    async (name) => {
      const components = await rendered(name)
      expect(components.size).toBeGreaterThan(0)
      expect(none(components, ['NoteEditor', 'TabStrip', ...SIDEBAR_TREE, ...NOTE_TEXT])).toEqual(
        [],
      )
    },
  )

  it('opens History without rendering the note’s text or the sidebar', async () => {
    const components = await rendered('Sheet open (History)')
    expect(components.get('HistoryPanel')).toBeGreaterThan(0)
    expect(none(components, ['TabStrip', ...SIDEBAR_TREE, ...NOTE_TEXT])).toEqual([])
  })

  it('opens the slash menu without rendering the window around it', async () => {
    const components = await rendered('Slash menu open')
    expect(components.get('SuggestionList')).toBeGreaterThan(0)
    expect(none(components, [...WINDOW, ...NOTE_TEXT])).toEqual([])
  })

  it('renders only the old and the new row of the sidebar on a page switch', async () => {
    // Both are top-level pages: the one open at launch and the next one shown.
    const components = await rendered('Page switch (sidebar row)')
    expect(components.get('TreeNode')).toBe(2)
    expect(components.get('NoteEditor')).toBeGreaterThan(0)
  })

  it('renders only the row unfolded on a sidebar expand', async () => {
    const components = await rendered('Sidebar expand')
    expect(components.get('TreeNode')).toBe(1)
    expect(none(components, ['App', 'TabStrip', 'NoteEditor', ...NOTE_TEXT])).toEqual([])
  })

  it('renders only the edited row and the rows holding it on a presence event', async () => {
    const components = await rendered('Presence event')
    expect(components.get('TreeNode')).toBe(depth(presencePage(h.items)))
    expect(none(components, ['TabStrip', 'NoteEditor', ...NOTE_TEXT])).toEqual([])
  })

  it('renders only the sidebar’s Server heading on a sync status event', async () => {
    const components = await rendered('Sync status event')
    expect(components.get('SyncIndicator')).toBe(1)
    expect(components.get('PageTree')).toBe(1)
    expect(none(components, ['App', 'TabStrip', 'NoteEditor', 'TreeNode', ...NOTE_TEXT])).toEqual(
      [],
    )
  })

  it('renders no sidebar rows or note text when another app changed a page', async () => {
    const components = await rendered('Sync vault-changed event')
    expect(none(components, ['TreeNode', ...NOTE_TEXT])).toEqual([])
  })
})
