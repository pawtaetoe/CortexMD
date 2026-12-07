// @vitest-environment jsdom
import { EditorContent, useEditor } from '@tiptap/react'
import { act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BlockHandle } from '../../editor/components/BlockHandle.jsx'
import { BlockKeys } from '../../editor/extensions/blockKeys.js'
import { createExtensions } from '../../editor/extensions/index.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'

vi.mock('../../vault/vault.js', () => ({
  listNotes: async () => [],
  searchNotes: async () => [],
  errorMessage: (error) => error.message,
}))
vi.mock('../github.js', async (actual) => ({
  ...(await actual()),
  githubBriefs: async (issues) => issues.map(() => null),
  onGitHubChanged: async () => () => {},
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE
Element.prototype.scrollIntoView = () => {}

const LOCAL = 'o/r#local-0f8fad5b-d9cb-469f-a165-70867728950e'
const codec = new MarkdownCodec()
let root, container, editor

function Harness({ markdown, issues, onError }) {
  const instance = useEditor({
    extensions: [...createExtensions(), BlockKeys],
    content: codec.parse(markdown),
  })
  useEffect(() => {
    editor = instance
  }, [instance])
  return (
    <BlockHandle
      editor={instance}
      codec={codec}
      notePath="here.md"
      onError={onError}
      issues={issues}
    >
      <EditorContent editor={instance} />
    </BlockHandle>
  )
}

async function mount(markdown, issues, onError = vi.fn()) {
  await act(async () =>
    root.render(<Harness markdown={markdown} issues={issues} onError={onError} />),
  )
  return onError
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  editor = null
})

const markdown = () => codec.serialize(editor.getJSON())
const items = () => [...document.querySelectorAll('[role="menu"] [data-item]')]
const item = (label) => items().find((element) => element.textContent.includes(label))

async function openMenuAt(text) {
  let pos = null
  editor.state.doc.descendants((node, at) => {
    if (pos === null && node.isText && node.text.includes(text)) pos = at + node.text.indexOf(text)
  })
  act(() => editor.commands.setTextSelection(pos))
  act(() => editor.commands.focus())
  // Tiptap's own focus lands a frame later, before a person could pick.
  await act(() => new Promise((resolve) => requestAnimationFrame(resolve)))
  act(() => {
    editor.view.dom.dispatchEvent(
      new KeyboardEvent('keydown', { key: '/', ctrlKey: true, bubbles: true, cancelable: true }),
    )
  })
}

const run = (element) =>
  act(async () => {
    element.click()
  })

describe('Turn into issue', () => {
  it('creates the issue from a to-do and links its line to it, checkbox gone', async () => {
    const create = vi.fn(async () => LOCAL)
    await mount('- [ ] Fix the sync loop\n- [ ] Write docs\n', { repos: ['o/r'], create })
    await openMenuAt('Fix')
    await run(item('Turn into issue'))
    expect(create).toHaveBeenCalledWith('o/r', 'Fix the sync loop')
    expect(markdown()).toBe(`- [[gh:${LOCAL}]]\n\n- [ ] Write docs\n`)
  })

  it('asks which repository when several are mirrored', async () => {
    const create = vi.fn(async () => LOCAL)
    await mount('- [ ] Plan\n', { repos: ['o/r', 'o/web'], create })
    await openMenuAt('Plan')
    await run(item('Turn into issue'))
    expect(create).not.toHaveBeenCalled()
    expect(items().map((each) => each.textContent)).toEqual(['o/r', 'o/web'])
    await run(item('o/web'))
    expect(create).toHaveBeenCalledWith('o/web', 'Plan')
    expect(markdown()).toBe(`- [[gh:${LOCAL}]]\n`)
  })

  it('is offered only on a to-do, and only with a repository mirrored', async () => {
    await mount('- [ ] Plan\n\nJust text\n', { repos: ['o/r'], create: vi.fn() })
    await openMenuAt('Just')
    expect(item('Turn into issue')).toBeUndefined()
    act(() => root.unmount())
    root = createRoot(container)
    await mount('- [ ] Plan\n', null)
    await openMenuAt('Plan')
    expect(item('Turn into issue')).toBeUndefined()
  })

  it('leaves the to-do as it was when the issue can’t be queued', async () => {
    const create = vi.fn(async () => {
      throw { message: 'No vault is open.' }
    })
    const onError = await mount('- [ ] Plan\n', { repos: ['o/r'], create })
    await openMenuAt('Plan')
    await run(item('Turn into issue'))
    expect(onError).toHaveBeenCalledWith({ message: 'No vault is open.' })
    expect(markdown()).toBe('- [ ] Plan\n')
  })
})
