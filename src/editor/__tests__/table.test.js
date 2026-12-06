import { describe, expect, it } from 'vitest'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
const roundTrip = (markdown) => codec.serialize(codec.parse(markdown))
const widthOf = (cell) => cell.attrs?.colwidth?.[0] ?? null
const widthsOf = (doc, row = 0) => doc.content[0].content[row].content.map(widthOf)

const TABLE = '| a   | b   | c   |\n| --- | --- | --- |\n| 1   | 2   | 3   |\n'

describe('table column widths', () => {
  it('keep a table nobody resized free of the comment', () => {
    expect(roundTrip(TABLE)).toBe(TABLE)
  })

  it('come from the comment above the table, for every row', () => {
    const doc = codec.parse(`<!-- column-widths: 160 - 240 -->\n${TABLE}`)
    expect(doc.content).toHaveLength(1)
    expect(widthsOf(doc)).toEqual([160, null, 240])
    expect(widthsOf(doc, 1)).toEqual([160, null, 240])
  })

  it('round-trip byte for byte', () => {
    const markdown = `Intro\n\n<!-- column-widths: 160 - 240 -->\n${TABLE}\nAfter\n`
    expect(roundTrip(markdown)).toBe(markdown)
  })

  it('are written once a column has one', () => {
    const doc = codec.parse(TABLE)
    doc.content[0].content.forEach((row) => (row.content[1].attrs = { colwidth: [199.6] }))
    expect(codec.serialize(doc)).toBe(`<!-- column-widths: - 200 - -->\n${TABLE}`)
  })

  it('parse quickly however many tables have them', () => {
    const markdown = Array.from({ length: 40 }, () => `<!-- column-widths: 160 - 240 -->\n${TABLE}`)
    const started = performance.now()
    const doc = codec.parse(markdown.join('\n'))
    expect(performance.now() - started).toBeLessThan(500)
    expect(doc.content).toHaveLength(40)
    expect(widthsOf({ content: [doc.content[39]] })).toEqual([160, null, 240])
  })

  it('leave a comment with no table below it as it was', () => {
    const doc = codec.parse('<!-- column-widths: 160 -->\n\nText\n')
    expect(doc.content.map((node) => node.type)).not.toContain('table')
  })
})
