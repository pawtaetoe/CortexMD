// @vitest-environment jsdom
import { getSchema } from '@tiptap/core'
import { describe, expect, it } from 'vitest'
import { createExtensions } from '../../editor/extensions/index.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { headingsOf, sameHeadings } from '../pageOutline.js'

const schema = getSchema(createExtensions())
const codec = new MarkdownCodec()
const docOf = (markdown) => schema.nodeFromJSON(codec.parse(markdown))
const outline = (markdown) => headingsOf(docOf(markdown)).map(({ level, text }) => [level, text])

describe('headingsOf', () => {
  it('lists h2 and h3 headings in order, leaving out h1 and h4', () => {
    expect(outline('# Top\n\n## Goals\n\n### Hiring\n\n#### Detail\n\n## Risks\n')).toEqual([
      [2, 'Goals'],
      [3, 'Hiring'],
      [2, 'Risks'],
    ])
  })

  it('gives a marked heading’s text without its marks', () => {
    expect(
      outline('## Goals for the **quarter**\n\n## See [the plan](https://example.com)\n'),
    ).toEqual([
      [2, 'Goals for the quarter'],
      [2, 'See the plan'],
    ])
  })

  it('gives each heading’s position in the document', () => {
    const doc = docOf('Intro.\n\n## Goals\n\nText.\n\n## Risks\n')
    const found = headingsOf(doc)
    expect(found.map(({ pos }) => doc.nodeAt(pos).textContent)).toEqual(['Goals', 'Risks'])
  })

  it('has nothing for an empty page', () => {
    expect(outline('')).toEqual([])
  })

  it('has nothing for one heading, and both for two', () => {
    expect(outline('Text.\n\n## Only\n\nMore.\n')).toEqual([])
    expect(outline('## One\n\n### Two\n')).toEqual([
      [2, 'One'],
      [3, 'Two'],
    ])
  })

  it('leaves out a heading with no text, so it counts toward none', () => {
    const doc = schema.nodeFromJSON({
      type: 'doc',
      content: [
        { type: 'heading', attrs: { level: 2 } },
        { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Goals' }] },
      ],
    })
    expect(headingsOf(doc)).toEqual([])
  })
})

describe('sameHeadings', () => {
  const goals = { level: 2, text: 'Goals', pos: 0 }
  const risks = { level: 2, text: 'Risks', pos: 9 }

  it('holds the same headings the same though they moved', () => {
    expect(
      sameHeadings(
        [goals, risks],
        [
          { ...goals, pos: 4 },
          { ...risks, pos: 13 },
        ],
      ),
    ).toBe(true)
  })

  it('tells apart a changed text, level or count', () => {
    expect(sameHeadings([goals, risks], [goals, { ...risks, text: 'Risk' }])).toBe(false)
    expect(sameHeadings([goals, risks], [goals, { ...risks, level: 3 }])).toBe(false)
    expect(sameHeadings([goals, risks], [goals])).toBe(false)
  })
})
