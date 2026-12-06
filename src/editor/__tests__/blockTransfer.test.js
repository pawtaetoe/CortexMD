// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { blockRange, currentBlock } from '../blockCommands.js'
import { pageTitle, transferBlocks } from '../blockTransfer.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
const BASE = { frontmatter: '', body: '', review: '', rev: 'r1' }
let editor

afterEach(() => editor?.destroy())

function open(markdown) {
  editor = new Editor({ extensions: createExtensions(), content: codec.parse(markdown) })
}

const markdown = () => codec.serialize(editor.getJSON())

function posOf(text) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    const at = node.isText ? node.text.indexOf(text) : -1
    if (at >= 0 && found === null) found = pos + at
  })
  return found
}

function blockOf(text) {
  editor.commands.setTextSelection(posOf(text))
  return currentBlock(editor.state)
}

// From the block holding `first` to the end of the one holding `last`.
const rangeOf = (first, last = first) => ({
  from: blockOf(first).pos,
  to: blockRange(blockOf(last)).to,
})

// A vault stand-in that records the commit; `exclusive` runs the write at once.
function fakeVault({ page = 'plan/step-one.md', commit } = {}) {
  const vault = {
    exclusive: vi.fn((write) => write(BASE)),
    subPagePath: vi.fn(async () => page),
    moveBlocks: vi.fn(async (base, body, blocks, to) => {
      await commit?.()
      return { ...base, body, sent: { blocks, to } }
    }),
  }
  return vault
}

describe('pageTitle', () => {
  it('takes the first line of text in the blocks', () => {
    open('Intro\n\n## Step **one**\n\nMore\n')
    expect(pageTitle(editor.state.doc, rangeOf('Step', 'More'))).toBe('Step one')
  })

  it('reads into a list or toggle for its first text', () => {
    open('- first item\n- second\n')
    expect(pageTitle(editor.state.doc, { from: 0, to: editor.state.doc.content.size })).toBe(
      'first item',
    )
  })

  it('cuts long text at the last word that fits in 60 characters', () => {
    const words = 'word '.repeat(20).trim()
    open(`${words}\n`)
    const title = pageTitle(editor.state.doc, rangeOf('word'))
    expect(title).toBe('word '.repeat(12).trim())
    expect(title.length).toBe(59)
  })

  it('cuts one long word at 60 characters', () => {
    open(`${'x'.repeat(61)}\n`)
    expect(pageTitle(editor.state.doc, rangeOf('x'))).toBe('x'.repeat(60))
  })

  it('keeps a title of exactly 60 characters whole', () => {
    open(`${'y'.repeat(60)}\n`)
    expect(pageTitle(editor.state.doc, rangeOf('y'))).toBe('y'.repeat(60))
  })

  it('is empty for blocks without text', () => {
    open('Before\n\n---\n\nAfter\n')
    const rule = editor.state.doc.firstChild.nodeSize
    expect(pageTitle(editor.state.doc, { from: rule, to: rule + 1 })).toBe('')
  })
})

describe('transferBlocks', () => {
  it('turns blocks into a sub-page and leaves a link in their place', async () => {
    open('Intro\n\nStep one\n\nStep two\n\nEnd\n')
    const vault = fakeVault()
    const to = await transferBlocks(
      editor,
      codec,
      rangeOf('Step one', 'Step two'),
      { kind: 'newPage' },
      vault,
    )

    expect(vault.subPagePath).toHaveBeenCalledWith('Step one')
    const page = { kind: 'newPage', title: 'Step one', path: 'plan/step-one.md' }
    expect(to).toEqual(page)
    expect(vault.moveBlocks).toHaveBeenCalledWith(
      BASE,
      'Intro\n\n[[plan/step-one]]\n\nEnd\n',
      'Step one\n\nStep two\n',
      page,
    )
    expect(markdown()).toBe('Intro\n\n[[plan/step-one]]\n\nEnd\n')
  })

  it('keeps a list item’s place in its list for the link', async () => {
    open('- one\n- two\n- three\n')
    const vault = fakeVault({ page: 'plan/two.md' })
    await transferBlocks(editor, codec, rangeOf('two'), { kind: 'newPage' }, vault)
    expect(vault.moveBlocks.mock.calls[0].slice(1, 3)).toEqual([
      '- one\n- [[plan/two]]\n- three\n',
      '- two\n',
    ])
    expect(markdown()).toBe('- one\n- [[plan/two]]\n- three\n')
  })

  it('moves blocks to another note, removing them here', async () => {
    open('Keep\n\nGo\n\nAlso keep\n')
    const vault = fakeVault()
    const to = { kind: 'note', path: 'other.md' }
    expect(await transferBlocks(editor, codec, rangeOf('Go'), to, vault)).toBe(to)
    expect(vault.subPagePath).not.toHaveBeenCalled()
    expect(vault.moveBlocks).toHaveBeenCalledWith(BASE, 'Keep\n\nAlso keep\n', 'Go\n', to)
    expect(markdown()).toBe('Keep\n\nAlso keep\n')
  })

  it('takes out the right blocks when text before them changes during the commit', async () => {
    open('Keep\n\nGo\n')
    const vault = fakeVault({
      commit: () => editor.commands.insertContentAt(1, 'Still '),
    })
    await transferBlocks(editor, codec, rangeOf('Go'), { kind: 'note', path: 'b.md' }, vault)
    expect(vault.moveBlocks.mock.calls[0][1]).toBe('Keep\n')
    expect(markdown()).toBe('Still Keep\n')
  })

  it('holds typing inside the moving blocks until the write is done', async () => {
    open('Keep\n\nGo\n')
    const inside = posOf('Go') + 2
    const plugins = editor.state.plugins.length
    let during
    const vault = fakeVault({
      commit: () => {
        editor.commands.insertContentAt(inside, ' more')
        editor.commands.insertContentAt(1, 'Still ')
        during = markdown()
      },
    })
    await transferBlocks(editor, codec, rangeOf('Go'), { kind: 'note', path: 'b.md' }, vault)
    expect(during).toBe('Still Keep\n\nGo\n')
    expect(markdown()).toBe('Still Keep\n')
    // The hold ends with the write.
    expect(editor.state.plugins).toHaveLength(plugins)
  })

  it('leaves the moved blocks out of undo, since the vault holds them elsewhere', async () => {
    open('Keep\n\nGo\n')
    editor.commands.insertContentAt(1, 'A ')
    await transferBlocks(editor, codec, rangeOf('Go'), { kind: 'note', path: 'b.md' }, fakeVault())
    editor.commands.undo()
    expect(markdown()).toBe('Keep\n')
  })

  it('leaves the note as it was when the commit fails', async () => {
    open('Keep\n\nGo\n')
    const failure = { code: 'STALE_REV', message: 'Changed.' }
    const vault = fakeVault({
      commit: () => {
        throw failure
      },
    })
    await expect(
      transferBlocks(editor, codec, rangeOf('Go'), { kind: 'note', path: 'b.md' }, vault),
    ).rejects.toBe(failure)
    expect(markdown()).toBe('Keep\n\nGo\n')
    editor.commands.insertContentAt(1, 'x')
    expect(markdown()).toBe('xKeep\n\nGo\n')
  })

  it('refuses blocks deleted before the write could start', async () => {
    open('Keep\n\nGo\n')
    const vault = fakeVault()
    const range = rangeOf('Go')
    vault.exclusive.mockImplementation(async (write) => {
      editor.commands.deleteRange(range)
      return write(BASE)
    })
    await expect(
      transferBlocks(editor, codec, range, { kind: 'note', path: 'b.md' }, vault),
    ).rejects.toMatchObject({ message: expect.stringContaining('deleted') })
    expect(vault.moveBlocks).not.toHaveBeenCalled()
  })

  it('reports a write the note saver refused', async () => {
    open('Keep\n\nGo\n')
    const vault = fakeVault()
    const unsaved = { code: 'UNSAVED_EDITS', message: 'Not saved.' }
    vault.exclusive.mockRejectedValue(unsaved)
    await expect(
      transferBlocks(editor, codec, rangeOf('Go'), { kind: 'newPage' }, vault),
    ).rejects.toBe(unsaved)
    expect(markdown()).toBe('Keep\n\nGo\n')
  })
})
