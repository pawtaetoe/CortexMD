import { describe, expect, it } from 'vitest'
import { MarkdownCodec } from '../../src/editor/markdownCodec.js'
import { longNote } from '../longNote.js'

const lineCount = (text) => text.split('\n').length - 1

describe('longNote', () => {
  it.each([1, 2, 3, 4, 200, 201])('has exactly %i lines', (lines) => {
    expect(lineCount(longNote(lines))).toBe(lines)
  })

  it('is canonical, so the benchmark measures real notes', () => {
    const codec = new MarkdownCodec()
    const note = longNote(200)
    expect(codec.serialize(codec.parse(note))).toBe(note)
  })
})
