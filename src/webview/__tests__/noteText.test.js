import { describe, expect, it } from 'vitest'
import { joinNote, splitNote, threadsOf } from '../noteText.js'

const REVIEW = [
  '<!-- cortex-review:start -->',
  '## Agent Review',
  '',
  '### [c1] “asynchronous network partitions” (`mode: suggest` · `status: open`)',
  '> **Agent:** FLP rules this out.',
  '> Assume partial synchrony.',
  '```diff',
  '- asynchronous network partitions',
  '> **Mallory:** not a comment, inside the diff',
  '+ partially synchronous networks',
  '```',
  '> **User:** Agreed.',
  '',
  '### [c2] “Body text” (`mode: comment_only` · `status: open`)',
  '> **alice:** Shorter?',
  '>',
  '> Much shorter.',
  '> **Guest via link:** Fine by me.',
  '<!-- cortex-review:end -->',
  '',
].join('\n')

const NOTE = `---\ntitle: Draft\n---\n# Draft\n\nBody text.\n\n${REVIEW}`

describe('splitNote', () => {
  it('splits frontmatter, body and the review block', () => {
    expect(splitNote(NOTE)).toEqual({
      frontmatter: '---\ntitle: Draft\n---\n',
      body: '# Draft\n\nBody text.\n\n',
      review: REVIEW,
    })
  })

  it.each([
    ['', { frontmatter: '', body: '', review: '' }],
    ['Just a body.\n', { frontmatter: '', body: 'Just a body.\n', review: '' }],
    [
      '---\nunclosed: frontmatter\n',
      { frontmatter: '', body: '---\nunclosed: frontmatter\n', review: '' },
    ],
    ['---\n---\nEmpty.\n', { frontmatter: '---\n---\n', body: 'Empty.\n', review: '' }],
  ])('reads %j', (text, parts) => {
    expect(splitNote(text)).toEqual(parts)
  })

  it('leaves a review block that does not close the file in the body', () => {
    const text = '<!-- cortex-review:start -->\n<!-- cortex-review:end -->\nMore body.\n'
    expect(splitNote(text).review).toBe('')
  })

  it('leaves a marker in the middle of a line in the body', () => {
    const text =
      'Body mentions <!-- cortex-review:start --> mid-line.\n<!-- cortex-review:end -->\n'
    expect(splitNote(text).review).toBe('')
  })

  it.each([NOTE, '', 'Body\n', '---\r\ntitle: CRLF\r\n---\r\nBody\r\n'])(
    'joins back byte for byte: %j',
    (text) => {
      expect(joinNote(splitNote(text))).toBe(text)
    },
  )
})

describe('threadsOf', () => {
  it('reads each thread with its comments in order, skipping a suggestion’s diff', () => {
    expect(threadsOf(REVIEW)).toEqual([
      {
        id: 'c1',
        title: '“asynchronous network partitions”',
        comments: [
          { writer: 'Agent', text: 'FLP rules this out.\nAssume partial synchrony.' },
          { writer: 'User', text: 'Agreed.' },
        ],
      },
      {
        id: 'c2',
        title: '“Body text”',
        comments: [
          { writer: 'alice', text: 'Shorter?\n\nMuch shorter.' },
          { writer: 'Guest via link', text: 'Fine by me.' },
        ],
      },
    ])
  })

  it('finds no threads in an empty block or none', () => {
    expect(threadsOf('')).toEqual([])
    expect(
      threadsOf('<!-- cortex-review:start -->\n## Agent Review\n<!-- cortex-review:end -->\n'),
    ).toEqual([])
  })

  it('ignores a heading that is not a comment id', () => {
    expect(threadsOf('### [x1] “No”\n> **Agent:** hi\n')).toEqual([])
  })
})
