import { describe, expect, it } from 'vitest'
import { joinNote, splitNote, threadsOf } from '../noteText.js'
import commentLines from './commentLines.json'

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
    [
      '--- \ntitle: Spaced\n---\t \nBody.\n',
      { frontmatter: '--- \ntitle: Spaced\n---\t \n', body: 'Body.\n', review: '' },
    ],
    [
      '---\t\r\ntitle: CRLF\r\n--- \r\nBody.\r\n',
      { frontmatter: '---\t\r\ntitle: CRLF\r\n--- \r\n', body: 'Body.\r\n', review: '' },
    ],
    [' ---\na: b\n---\n', { frontmatter: '', body: ' ---\na: b\n---\n', review: '' }],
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
          {
            id: 'o8d0d9bb739561315',
            writer: 'Agent',
            text: 'FLP rules this out.\nAssume partial synchrony.',
          },
          { id: 'o5a848a883d582db8', writer: 'User', text: 'Agreed.' },
        ],
      },
      {
        id: 'c2',
        title: '“Body text”',
        comments: [
          { id: 'oa7544c57912cc44a', writer: 'alice', text: 'Shorter?\n\nMuch shorter.' },
          { id: 'o042662190e3598b7', writer: 'Guest via link', text: 'Fine by me.' },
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

  // vault-core's tests hold the same ids (crates/vault-core/src/notes/review.rs).
  it('gives comments with no id line the ids vault-core does, and reads those with one', () => {
    const idsOf = (...lines) =>
      threadsOf(['### [c1] “x”', ...lines, ''].join('\n'))[0].comments.map(({ id }) => id)
    expect(idsOf('> **bob:** ok', '> **bob:** ok')).toEqual([
      'o4b0e287fe8aa7e4a',
      'o4b0e297fe8aa7ffd',
    ])
    expect(
      idsOf(
        '> **bob:** ok',
        '<!-- cortex-comment:o4b0e297fe8aa7ffd -->',
        '<!-- cortex-comment:stray -->',
        '> **bob:** ok',
        '> **bob:** ok',
        '<!-- cortex-comment:9f -->',
      ),
    ).toEqual(['o4b0e297fe8aa7ffd', expect.stringMatching(/^o[0-9a-f]{16}$/), '9f'])
    const [owner] = idsOf('> **bob:** See [[plan]] à midi')
    expect(idsOf('> **bob:** See [[?0123456789abcdef]] à midi')).toEqual([owner])
  })

  it('ignores a heading that is not a comment id', () => {
    expect(threadsOf('### [x1] “No”\n> **Agent:** hi\n')).toEqual([])
  })
})

// vault-core's tests read the same cases, and hold the writer to them.
describe('comments that quote the format', () => {
  const commentsOf = (lines) => threadsOf(`### [c1] “x”\n${lines}`)[0].comments
  const BREAKS = /\r\n|[\n\r\v\f\u0085\u2028\u2029]/

  it.each(commentLines.typed)('reads $typed as one comment', ({ typed, written, read }) => {
    expect(commentsOf(written)).toEqual([
      { id: expect.any(String), writer: 'mallory', text: read ?? typed },
    ])
  })

  it.each(commentLines.existing)('reads $lines as it always has', ({ lines, read }) => {
    expect(commentsOf(lines)).toEqual(read)
  })

  // vault-core's `push_quoted`.
  const written = (writer, typed) =>
    typed
      .trim()
      .split(BREAKS)
      .map((line) => line.trimEnd())
      .map((line, at) => {
        if (at === 0) return `> **${writer}:** ${line}\n`
        if (line === '') return '>\n'
        const poses = line.startsWith('**') && line.includes(':**')
        return poses ? `> \\${line} \n` : `> ${line}\n`
      })
      .join('')

  it('writes the shared cases as vault-core does', () => {
    for (const { typed, written: lines } of commentLines.typed) {
      expect(written('mallory', typed)).toBe(lines)
    }
  })

  it('reads any mix of the format’s pieces back as typed', () => {
    const pieces = ['**', ':**', ':** ', '**alice:** ok', '\\', ' ', '\n', '\r', '\u2028', '> ']
    pieces.push('> **bob:** hi', '<!-- cortex-comment:9f -->', '### [c1] “x”', '```diff', 'é')
    // A fixed seed, so a failure comes back.
    let seed = 7
    const pick = (count) => {
      seed = (seed * 48271) % 2147483647
      return seed % count
    }
    for (let round = 0; round < 5000; round += 1) {
      const typed = Array.from({ length: 1 + pick(12) }, () => pieces[pick(pieces.length)]).join('')
      if (typed.trim() === '') continue
      const text = typed
        .trim()
        .split(BREAKS)
        .map((line) => line.trimEnd())
        .join('\n')
      const both = commentsOf(written('ann', typed) + written('bob', 'Next.'))
      expect(both.map(({ writer, text }) => [writer, text])).toEqual([
        ['ann', text],
        ['bob', 'Next.'],
      ])
    }
  })
})
