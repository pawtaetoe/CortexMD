import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { codec as wasmCodec, loadCodecFrom } from '../../webview/codec.js'
import { MarkdownCodec } from '../markdownCodec.js'

const FIXTURES_DIR = join(import.meta.dirname, 'fixtures')
// md-codec's codec_cases.rs reads the same file.
const LETTERS_AND_NUMBERS = JSON.parse(
  readFileSync(join(import.meta.dirname, 'lettersAndNumbers.json'), 'utf8'),
)
// Notes whose save once dropped text, also read by md-codec's codec_cases.rs.
const KEPT_TEXT = JSON.parse(readFileSync(join(import.meta.dirname, 'keptText.json'), 'utf8'))
loadCodecFrom(readFileSync(join(import.meta.dirname, '../../webview/codec/md_codec_bg.wasm')))

// The JS codec the app's editor writes with, and md-codec's WASM build the web view uses,
// pass the same cases.
describe.each([
  ['JS', new MarkdownCodec()],
  ['WASM', wasmCodec],
])('%s codec', (_name, codec) => {
  const roundTrip = (markdown) => codec.serialize(codec.parse(markdown))

  describe('canonical fixtures round-trip byte-for-byte', () => {
    const fixtures = readdirSync(FIXTURES_DIR).filter((name) => name.endsWith('.md'))

    it.each(fixtures)('%s', (name) => {
      const markdown = readFileSync(join(FIXTURES_DIR, name), 'utf8')
      expect(roundTrip(markdown)).toBe(markdown)
    })
  })

  it.each(KEPT_TEXT)('keeps all text of $name', ({ markdown, saved }) => {
    expect(roundTrip(markdown)).toBe(saved)
    expect(roundTrip(saved)).toBe(saved)
  })

  describe('non-canonical input normalizes, then stays stable', () => {
    const cases = [
      ['underscore emphasis', '_em_ and __strong__\n', '*em* and **strong**\n'],
      ['lowercase callout kind', '> [!info] Note\n> Body\n', '> [!INFO] Note\n> Body\n'],
      ['missing final newline', 'Text', 'Text\n'],
      ['extra final newlines', 'Text\n\n\n', 'Text\n'],
      [
        'unpadded agent table',
        '| a | bb |\n| --- | --- |\n| ccc | d |\n',
        '| a   | bb  |\n| --- | --- |\n| ccc | d   |\n',
      ],
      [
        'tilde fence around backticks',
        '~~~\n```\ninner\n```\n~~~\n',
        '````\n```\ninner\n```\n````\n',
      ],
      ['fence longer than needed', '`````js\nplain\n`````\n', '```js\nplain\n```\n'],
      [
        'bare URL with a bracket',
        'Visit https://example.com/path] ok\n',
        'Visit [https://example.com/path\\]](https://example.com/path]) ok\n',
      ],
      [
        'bare URL with a bracket pair',
        'Link https://example.com/?q=[x] end\n',
        'Link [https://example.com/?q=\\[x\\]](https://example.com/?q=[x]) end\n',
      ],
      [
        'single-quoted link title',
        `[a](https://x.y 'say "hi"')\n`,
        '[a](https://x.y "say \\"hi\\"")\n',
      ],
      ['brackets in link text', '[a [b] c](https://x.y)\n', '[a \\[b\\] c](https://x.y)\n'],
      [
        'escape after a code block in a list item',
        '- a\n  ```\n  x\n  ```\n  \\*b\n',
        '- a\n  ```\n  x\n  ```\n\n  \\*b\n',
      ],
      ['hard break leading a paragraph', '\\\nA\n', 'A\n'],
      ['blank code span leading a list item', '- ` ` x\n', '- x\n'],
      ['link label ending a heading in a space', '# a [0 ](u)\n', '# a [0](u)\n'],
      ['encoded space ending a list item', '- a&#32;\n', '- a\n'],
      ['encoded tab ending a heading', '## **a**&#9;\n', '## **a**\n'],
      ['encoded space ending a quoted list item', '> - a&#32;\n', '> - a\n'],
      ['encoded space ending an ordered item', '1. a&#32;\n2. b\n', '1. a\n2. b\n'],
      [
        'link label ending a callout in an ordered item',
        '1. a\n   > [!INFO]\n   > A [A ](https://x.y/0)\n',
        '1. a\n   > [!INFO]\n   > A [A](https://x.y/0)\n',
      ],
      ['lazy line after a `#` line in a list item', '- A\nb #\nc\n', '- A\n  b #\n\nc\n'],
      ['later paragraph in an ordered item', '1. a\n\n   p\n   q\n', '1. a\n\n   p\n   q\n'],
      [
        'lazy line in a bullet item inside an ordered item',
        '1. x\n   - a\n   b #\n   c\n',
        '1. x\n   - a\n     b #\n\n   c\n',
      ],
      ['code block leading a bullet item', '- ```\n  x\n  ```\n', '- &nbsp;\n  ```\n  x\n  ```\n'],
      ['blank first line before a nested list', '- &#32;\n  - b\n', '- &nbsp;\n  - b\n'],
      [
        'code block leading an ordered item',
        '1. &nbsp;\n   ```\n   x\n   ```\n',
        '1. &nbsp;\n   ```\n   x\n   ```\n',
      ],
      ['empty ordered item', '1.\n', '1. \n'],
      ['empty ordered item before another', '1.\n2. b\n', '1. \n2. b\n'],
      ['nested empty ordered item', '1. a\n\n   1.\n', '1. a\n   1. &nbsp;\n'],
      ['empty ordered item in a bullet item', '- a\n  1.\n', '- a\n  1. &nbsp;\n'],
      ['ordered item opening with a list', '1.\n   - a\n', '1. &nbsp;\n   - a\n'],
      ['nested empty bullet item', '- a\n\n  -\n', '- a\n  - &nbsp;\n'],
      ['nested empty item after another', '- a\n  - b\n  -\n', '- a\n  - b\n  - &nbsp;\n'],
      // A `-` right under an item's text underlines it as a heading (CommonMark
      // setext), so it is not an item.
      ['dash under item text', '- a\n  -\n', '- ## a\n'],
      ['heading leading a bullet item', '- # a\n', '- # a\n'],
      ['heading leading an ordered item', '1. ## a\n   - b\n2. c\n', '1. ## a\n   - b\n2. c\n'],
      ['heading under an empty first line', '- &nbsp;\n  # a\n', '- # a\n'],
      ['hashes after a task box, which are text', '- [ ] # a\n', '- [ ] \\# a\n'],
      [
        'code block on an ordered marker line',
        '1. ```js\n   if x:\n     y\n\n   1. z\n   ```\n   after\n2. b\n',
        '1. &nbsp;\n   ```js\n   if x:\n     y\n   \n   1. z\n   ```\n\n   after\n2. b\n',
      ],
      ['inline code on an ordered marker line', '1. ```x``` b\n', '1. `x` b\n'],
      [
        'code block on a task marker line',
        '- [ ] ```\n  x\n    y\n  ```\n',
        '- [ ] \n  ```\n  x\n    y\n  ```\n',
      ],
      [
        'code block on a task marker line, set in under its text',
        '- [x] ```\n      x\n        y\n      ```\n      after\n',
        '- [x] \n  ```\n  x\n    y\n  ```\n\n  after\n',
      ],
      [
        'code block on a task marker line after a bullet item',
        '- a\n- [ ] ```js\n  x\n  ```\n',
        '- a\n\n- [ ] \n  ```js\n  x\n  ```\n',
      ],
      [
        'table in a task item with no text',
        '- [ ] \n  | x   | y   |\n  | --- | --- |\n  | 1   | 2   |\n',
        '- [ ] \n  | x   | y   |\n  | --- | --- |\n  | 1   | 2   |\n',
      ],
      [
        'toggle in an ordered item',
        '1. a\n   <details>\n   <summary>s</summary>\n\n   b\n\n   </details>\n2. c\n',
        '1. a\n   <details>\n   <summary>s</summary>\n   \n   b\n   \n   </details>\n2. c\n',
      ],
      [
        'unindented toggle after an ordered item',
        '1. a\n<details>\n<summary>s</summary>\n\nb\n\n</details>\n',
        '1. a\n\n<details>\n<summary>s</summary>\n\nb\n\n</details>\n',
      ],
      [
        'embed and table in ordered items',
        '1. a\n   ![[b.png]]\n2. c\n   | x   |\n   | --- |\n   | y   |\n',
        '1. a\n   ![[b.png]]\n2. c\n   | x   |\n   | --- |\n   | y   |\n',
      ],
      [
        'embed after a lone ordered marker',
        '1.\n\n1. a\n   ![[b.png]]\n',
        '1. \n2. a\n   ![[b.png]]\n',
      ],
      [
        'ordered item in a bullet item in an ordered item',
        '1. a\n   - b\n     1. x\n     2. y\n   - c\n',
        '1. a\n   - b\n     1. x\n     2. y\n   - c\n',
      ],
      [
        'empty ordered item in a bullet item in an ordered item',
        '1. a\n   - b\n     1.\n',
        '1. a\n   - b\n     1. &nbsp;\n',
      ],
      [
        'paragraph after a nested ordered list',
        '1. a\n   1. b\n\n   c\n',
        '1. a\n   1. b\n\n   c\n',
      ],
      [
        'numbered line in code in an ordered item',
        '1. a\n   ```\n   1. x\n   ```\n',
        '1. a\n   ```\n   1. x\n   ```\n',
      ],
      ['ordered markers set in unevenly', '1. a\n    1. b\n   2. c\n', '1. a\n   1. b\n   2. c\n'],
      ['indented code fence', 'a\n\n  ```js\n  x\n  ```\n', 'a\n\n```js\nx\n```\n'],
      ['divider under text in an item', '- a\n\n  ---\n- b\n', '- a\n\n  ---\n- b\n'],
      [
        'blocks after a nested list and a quote',
        '- a\n  1. x\n\n  > q\n\n  ![[b.png]]\n',
        '- a\n  1. x\n\n  > q\n\n  ![[b.png]]\n',
      ],
      [
        'trailing space in a task item beside a bullet list',
        '- x\n\n- [x] a\n\n  b [c ](u)\n- [x] d\n',
        '- x\n\n- [x] a\n\n  b [c](u)\n- [x] d\n',
      ],
      ['underlined heading over two lines', 'a\nb\n---\n', '## a b\n'],
      ['rule opening the note', '***\n\na\n\n***\n', '***\n\na\n\n---\n'],
      ['rule alone', '---\n', '***\n'],
      ['rules together at the top', '--- \n---\na\n', '***\n\n---\n\na\n'],
      ['rule below blank lines', '\n\n---\n', '\n\n---\n'],
      [
        'emphasis after a code span holding backticks',
        '`` 0 ``` `` *a* `b`\n',
        '` 0 ``` ` *a* `b`\n',
      ],
      ['emphasis after a code span ending in a backslash', '`\\` *a* `b`\n', '`\\` *a* `b`\n'],
      ['emphasis after a backtick in a link address', '[a](u`x) *b* `c`\n', '[a](u`x) *b* `c`\n'],
      ['emphasis before an escaped emoji', '*a*\\😀\n', '*a*\\😀\n'],
      [
        'bracket line before an escaped bracket',
        '[\n[0 \\](https://x.y/a)\n',
        '[\n\\[0 \\]([https://x.y/a](https://x.y/a))\n',
      ],
      ['escaped bracket closed after emphasis', '\\[a *b* c](u)\n', '[a *b* c\\](u)\n'],
      ['escaped definition over two lines', '\\[a\nb]: c\n', '[a\nb\\]: c\n'],
      ['bracketed emphasis before a colon', 'q [*a*]: c\n', 'q [*a*]: c\n'],
      ['heading ending in an escaped `#`', '# a \\#\n', '# a \\#\n'],
      ['bracket before a wikilink', '\\[[[w]]\n', '\\[[[w]]\n'],
      ['bracket before a wikilink and a link end', '\\[[[w|a]](u)\n', '\\[[[w|a]](u)\n'],
      ['emphasized bracket before a wikilink', '*[*[[w]]\n', '*[*[[w]]\n'],
      [
        'row longer than the header',
        '| N | A |\n| :-: | --: |\n| 1 | 2 | 3 |\n',
        '| N   | A   |     |\n| :---: | ---: | --- |\n| 1   | 2   | 3   |\n',
      ],
      [
        'row with blank extra cells',
        '| N | A |\n| --- | --- |\n| 1 | 2 | |\n',
        '| N   | A   |\n| --- | --- |\n| 1   | 2   |\n',
      ],
      [
        'row shorter than the header',
        '| N | A |\n| --- | --- |\n| 1 |\n',
        '| N   | A   |\n| --- | --- |\n| 1   |     |\n',
      ],
      ['tilde fence with a backtick in its language', '~~~a`b\nx\n~~~\n', '~~~a`b\nx\n~~~\n'],
      ['the same around tildes', '~~~~a`b\n~~~\n~~~~\n', '~~~~a`b\n~~~\n~~~~\n'],
      ['backslash ending a line of raw HTML', '<b>\nq\\\nr\n', '&lt;b&gt;\nq\\\\\nr\n'],
      ['neighbouring numbered lists', '1. a\n\n1) b\n\n1. c\n', '1. a\n\n1) b\n\n1. c\n'],
      [
        'neighbouring numbered lists in an item',
        '- a\n  1. b\n\n  3) c\n',
        '- a\n  1. b\n\n  3) c\n',
      ],
      [
        'neighbouring numbered lists in a toggle',
        '<details>\n<summary>s</summary>\n\n1. a\n\n1) b\n\n</details>\n',
        '<details>\n<summary>s</summary>\n\n1. a\n\n1) b\n\n</details>\n',
      ],
      ['mixed delimiters without a blank line', '1. a\n2) b\n', '1. a\n2. b\n'],
      ['one delimiter across a blank line', '1) a\n\n1) b\n', '1. a\n2. b\n'],
      [
        'lettered list after bullets in an item',
        '1. a\n   - b\n\n   i. c\n',
        '1. a\n   - b\n\n   i. c\n',
      ],
      [
        'lettered list after a bullet ending in a heading',
        '- a\n  - b\n    # c\n  i. d\n  ii. e\n',
        '- a\n  - b\n    # c\n  i. d\n  ii. e\n',
      ],
      ['empty quote in a numbered item', '1. a\n   >\n2. b\n', '1. a\n2. b\n'],
      ['empty heading in a numbered item', '1.\n   ##\n   a\n', '1. &nbsp;\n   ## \n\n   a\n'],
      ['empty lettered item under item text', '1. a\n   b. \n', '1. a\n   b. &nbsp;\n'],
      ['quote ending in a list only our reader knows', '> 1. \nb\n', '> 1. \n\nb\n'],
    ]

    it.each(cases)('%s', (_label, input, canonical) => {
      expect(roundTrip(input)).toBe(canonical)
      expect(roundTrip(canonical)).toBe(canonical)
    })
  })

  describe('prose is never misread as syntax', () => {
    it.each([
      ['dollar amounts', 'It costs $5 and $10 per seat.\n'],
      ['empty document', ''],
    ])('%s', (_label, markdown) => {
      expect(roundTrip(markdown)).toBe(markdown)
    })
  })

  describe('toggles', () => {
    const types = (node) => [node.type, ...(node.content ?? []).flatMap(types)]

    it('parse into a summary and a body', () => {
      const doc = codec.parse(
        '<details>\n<summary>Title *here*</summary>\n\nBody\n\n<details>\n<summary>Inner</summary>\n\n</details>\n\n</details>\n',
      )
      expect(doc.content).toHaveLength(1)
      const [summary, body] = doc.content[0].content
      expect(summary).toMatchObject({ type: 'detailsSummary', content: [{ text: 'Title ' }, {}] })
      expect(body.content.map((block) => block.type)).toEqual(['paragraph', 'details'])
    })

    it('stay text when never closed', () => {
      const doc = codec.parse('<details>\n<summary>Open</summary>\n\nNo end\n')
      expect(types(doc)).not.toContain('details')
    })

    it.each([
      ['toggle', '- a\n  <details>\n  <summary>x</summary>\n  \n  y\n  \n  </details>\n'],
      ['callout', '- a\n  > [!INFO]\n  > y\n'],
    ])('and callouts keep paragraphs in a list item: %s', (_label, markdown) => {
      const body = codec.parse(markdown).content[0].content[0].content[1]
      expect(types(body).slice(-2)).toEqual(['paragraph', 'text'])
      expect(roundTrip(markdown)).toBe(markdown)
    })

    it('ignore the `:::` syntax of the upstream extension', () => {
      const markdown = ':::detailsSummary\nText\n:::\n'
      expect(types(codec.parse(markdown))).not.toContain('detailsSummary')
    })
  })

  describe('edge spaces in headings and list items are dropped once', () => {
    const text = (value) => [{ type: 'text', text: value }]
    const item = (type, value) => ({
      type,
      ...(type === 'taskItem' ? { attrs: { checked: false } } : {}),
      content: [{ type: 'paragraph', content: text(value) }],
    })
    const docs = [
      ['leading space in a bullet item', 'bulletList', item('listItem', ' a'), '- a\n'],
      ['leading space in an ordered item', 'orderedList', item('listItem', ' a'), '1. a\n'],
      ['spaces around a task item', 'taskList', item('taskItem', ' a '), '- [ ] a\n'],
      ['backslash before a space', 'bulletList', item('listItem', 'a\\ '), '- a\\\\\n'],
    ]

    it.each(docs)('%s', (_label, list, listItem, expected) => {
      const markdown = codec.serialize({
        type: 'doc',
        content: [{ type: list, content: [listItem] }],
      })
      expect(markdown).toBe(expected)
      expect(roundTrip(markdown)).toBe(markdown)
    })

    it('trailing space in a heading', () => {
      const heading = { type: 'heading', attrs: { level: 2 }, content: text('a\t ') }
      expect(codec.serialize({ type: 'doc', content: [heading] })).toBe('## a\n')
    })

    it('paragraph outside a list keeps its spaces', () => {
      const paragraph = { type: 'paragraph', content: text(' a ') }
      expect(codec.serialize({ type: 'doc', content: [paragraph] })).toBe(' a \n')
      const quote = { type: 'blockquote', content: [{ type: 'paragraph', content: text('a ') }] }
      expect(codec.serialize({ type: 'doc', content: [quote] })).toBe('> a \n')
    })
  })

  describe('tables whose `---` row has another number of columns stay text', () => {
    it.each([
      [
        'fewer delimiter columns',
        '| Name | Age |\n| --- |\n| Bob | 3 |\n',
        '| Name | Age |\n| --- |\n| Bob | 3 |\n',
      ],
      [
        'more delimiter columns',
        '| Name |\n| --- | --- |\n| Bob | 3 |\n',
        '| Name |\n| --- | --- |\n| Bob | 3 |\n',
      ],
      [
        'under a line of text',
        'a\n| N | A |\n| --- |\n| B | 3 |\nb\n',
        'a\n| N | A |\n| --- |\n| B | 3 |\nb\n',
      ],
      [
        'in a bullet',
        '- x\n  | N | A |\n  | --- |\n  | B | 3 |\n',
        '- x\n  | N | A |\n  | --- |\n  | B | 3 |\n',
      ],
      [
        'on a bullet line',
        '- | N | A |\n  | --- |\n  | B | 3 |\n',
        '- | N | A |\n  | --- |\n  | B | 3 |\n',
      ],
      ['in a task', '- [ ] x\n  | N | A |\n  | --- |\n', '- [ ] x\n  | N | A |\n  | --- |\n'],
      ['in a numbered item', '1. x\n   | N | A |\n   | --- |\n', '1. x\n| N | A |\n| --- |\n'],
      [
        'in a quote',
        '> | N | A |\n> | --- |\n> | B | 3 |\n',
        '> | N | A |\n> | --- |\n> | B | 3 |\n',
      ],
      [
        'with an alignment colon',
        '| N | A |\n| :-- |\n| B | 3 |\n',
        '| N | A |\n| :-- |\n| B | 3 |\n',
      ],
      [
        'with an escaped pipe in its header',
        '| a \\| b | c |\n| --- | --- | --- |\n',
        '| a | b | c |\n\\| --- | --- | --- |\n',
      ],
      [
        'without outer pipes',
        'x | y | z\n--- | ---\n1 | 2 | 3\n',
        'x | y | z\n\\--- | ---\n1 | 2 | 3\n',
      ],
      [
        'above an even table',
        'a\n| N | A |\n| --- |\n| x | y |\n| --- | --- |\n| 1 | 2 |\n',
        'a\n| N | A |\n| --- |\n\n| x   | y   |\n| --- | --- |\n| 1   | 2   |\n',
      ],
      ['escaped to stay text', 'a | b\n\\| --- | --- |\n', 'a | b\n\\| --- | --- |\n'],
    ])('%s', (_name, markdown, expected) => {
      expect(codec.parse(markdown).content[0].type).not.toBe('table')
      expect(roundTrip(markdown)).toBe(expected)
      expect(roundTrip(expected)).toBe(expected)
    })
  })

  describe('links no app opens are saved as written', () => {
    it.each([
      ['inline', 'see [a *b* \\_c](obsidian://x?a=1&b=2 "t") end\n'],
      ['reference', 'x [**a**][r] y\n\n[r]: obsidian://x "t"\n'],
      ['collapsed reference', '[r][]\n\n[r]: obsidian://x "t"\n'],
      ['shortcut reference', '[r]\n\n[r]: obsidian://x "t"\n'],
      ['reference in a numbered item', '1. [a][r]\n\n[r]: obsidian://x "t"\n'],
      ['reference in a task', '- [ ] [a][r]\n\n[r]: obsidian://x "t"\n'],
      [
        'reference in a toggle title',
        '<details>\n<summary>[a][r]</summary>\n\nb\n\n</details>\n\n[r]: obsidian://x "t"\n',
      ],
      ['reference before text like a link’s', '[a]\\(b)\n\n[a]: slack://x\n'],
      ['definitions above text', '[a]: obsidian://x\n[b]: <slack://y z>\ntext\n'],
      ['definition in a quote', '> [a]: obsidian://x\n'],
      ['repeated definition', '[a]: obsidian://x\n[a]: slack://y\n'],
      ['autolink', '<obsidian://x>\n'],
      ['autolink without slashes', 'call <tel:123> *now*\n'],
      ['image', '![a](obsidian://x "t")\n'],
      ['reference image', 't ![a][r] u\n\n[r]: obsidian://x "t"\n'],
      ['image in a web link', '[![a](slack://x)](https://s.t)\n'],
      ['bold', '**x [a](slack://y) z**\n'],
      [
        'in a table',
        '| a                 | b   |\n| ----------------- | --- |\n| [`c\\|d`](obs://x) | e   |\n',
      ],
      ['javascript', '[a](JaVaScript:alert(1))\n'],
      ['javascript with entities', '[a](java&#115;cript&colon;x)\n'],
      ['javascript after a space', '[a](< javascript:x>)\n'],
      ['data', '[a](data:text/html,<b>x</b>)\n'],
      ['file', '<file:///etc/passwd>\n'],
      ['escaped by hand', '\\[a](obsidian://x)\n'],
    ])('%s', (_name, markdown) => {
      expect(roundTrip(markdown)).toBe(markdown)
      expect(JSON.stringify(codec.parse(markdown))).not.toMatch(/"href":"(?!https)/)
    })
  })

  describe('images and unused definitions are saved as written', () => {
    it.each([
      ['image', '![a](https://x.y/i.png)\n'],
      ['image with a title and formatting', 't ![a *b* \\_c](https://x.y/i.png "t") u\n'],
      ['image without alt text', '![](https://x.y/i.png)\n'],
      ['relative image', '![a](img/x.png)\n'],
      ['image path with a space', `![a](<img/x y.png> 't')\n`],
      ['reference images', '![a][r] ![r][] ![r]\n\n[r]: https://x.y/i.png "t"\n'],
      ['badge', '[![a](https://i.j/k.svg "t")](https://x.y "u")\n'],
      ['badge with brackets', '[![a \\[x\\]](k.svg) \\[b\\](c)](https://x.y)\n'],
      ['images in lists', '- ![a](i)\n  - b ![c](d)\n'],
      ['image in a numbered item', '1. ![a](i)\n'],
      ['image in a task', '- [ ] ![a](i)\n'],
      ['image in a quote', '> ![a](i)\n'],
      ['image in a heading', '## a ![b](i) c\n'],
      [
        'images in a table',
        '| ![a](i)    | b            |\n| ---------- | ------------ |\n| ![a\\|b](i) | [![c](d)](e) |\n',
      ],
      ['images in bold', '**![a](i)![b](j) c**\n'],
      ['image beside other formatting', '![a](i)**![b](j) c**\n'],
      ['images on lines of their own', '![a](i)\n![b](j)\n'],
      ['image beside an embed', '![a](i)\n\n![[b.png]]\n'],
      ['link after an exclamation mark', 'a\\![b](https://x.y)\n'],
      ['image escaped by hand', '!\\[a](i)\n'],
      ['link without text', 'a [](https://x.y "t") b\n'],
      ['unused definitions', 'a\n\n[r]: https://x.y "t"\n[s]: <b c>\ntext\n'],
      ['unused definition in a list', '- a\n\n  [r]: https://x.y\n- b\n'],
      ['unused definition in a quote', '> a\n>\n> [r]: https://x.y\n'],
      ['unused definition above an escaped embed', '[r]: u\n\\![[p]] b\n'],
      ['definitions with one label', '[r]: https://x.y\n[r]: https://x.z\n'],
      ['definition named by escaped text', '\\[r] !\\[r]\n\n[r]: https://x.y\n'],
      ['definition named in an image', '![a [r] b](i)\n\n[r]: https://x.y\n'],
    ])('%s', (_name, markdown) => {
      expect(roundTrip(markdown)).toBe(markdown)
    })
  })

  describe('a definition goes once only links with its address use it', () => {
    it.each([
      ['only used by a link', '[a][r]\n\n[r]: https://x.y "t"\n', '[a](https://x.y "t")\n'],
      ['repeated', '[a][r]\n\n[r]: https://x.y\n[r]: https://x.y\n', '[a](https://x.y)\n'],
      [
        'used by a link and an image',
        '[a][r] ![b][r]\n\n[r]: https://x.y\n',
        '[a](https://x.y) ![b][r]\n\n[r]: https://x.y\n',
      ],
      [
        'used by a badge’s image',
        '[![a][i]][p]\n\n[i]: https://i.j\n[p]: https://x.y\n',
        '[![a][i]](https://x.y)\n\n[i]: https://i.j\n',
      ],
      [
        'used in a tag',
        '<b>[a][r]</b>\n\n[r]: https://x.y\n',
        '&lt;b&gt;\\[a]\\[r]&lt;/b&gt;\n\n[r]: https://x.y\n',
      ],
      [
        'used in a task beside a bullet',
        '- x\n- [ ] b\n\n  [a][r]\n\n[r]: https://x.y\n',
        '- x\n\n- [ ] b\n\n  [a](https://x.y)\n',
      ],
    ])('%s', (_name, markdown, expected) => {
      expect(roundTrip(markdown)).toBe(expected)
      expect(roundTrip(expected)).toBe(expected)
    })
  })

  it('an edited link no app opens is saved as its text', () => {
    const plain = { type: 'text', text: '[a](obsidian://x', marks: [{ type: 'plainLink' }] }
    const content = [plain, { type: 'text', text: ' *b*' }]
    const doc = { type: 'doc', content: [{ type: 'paragraph', content }] }
    expect(codec.serialize(doc)).toBe('\\[a](obsidian://x \\*b\\*\n')
  })

  it('neighbouring numbered lists from the editor stay apart', () => {
    const list = (text) => ({
      type: 'orderedList',
      content: [
        {
          type: 'listItem',
          content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
        },
      ],
    })
    const markdown = codec.serialize({ type: 'doc', content: ['a', 'b', 'c'].map(list) })
    expect(markdown).toBe('1. a\n\n1) b\n\n1. c\n')
    expect(roundTrip(markdown)).toBe(markdown)
  })

  describe('initials, letters and numbers are saved as written', () => {
    const paragraph = (text) => ({ type: 'paragraph', content: [{ type: 'text', text }] })

    it.each(LETTERS_AND_NUMBERS.saves)('%s', (_name, markdown, expected) => {
      expect(roundTrip(markdown)).toBe(expected)
      expect(roundTrip(expected)).toBe(expected)
    })

    it.each(LETTERS_AND_NUMBERS.typed)('typed: %s', (_name, paragraphs, expected) => {
      const doc = { type: 'doc', content: paragraphs.map(paragraph) }
      expect(codec.serialize(doc)).toBe(expected)
      expect(codec.parse(expected)).toEqual(doc)
    })

    it('letters typed in a lettered list stay in their item', () => {
      const items = ['x\nb. y', 'z'].map((text) => ({
        type: 'listItem',
        content: [paragraph(text)],
      }))
      const list = { type: 'orderedList', attrs: { type: 'a' }, content: items }
      const doc = { type: 'doc', content: [list, paragraph('c. w')] }
      const markdown = codec.serialize(doc)
      expect(markdown).toBe('a. x\n   b. y\nb. z\n\nc\\. w\n')
      expect(codec.parse(markdown)).toEqual(doc)
    })
  })

  // Text typed in the editor must come back as the same text, never as syntax.
  describe('literal text survives serialize then parse', () => {
    const literals = [
      '# not a heading',
      '1. not a list',
      '1) not a list',
      '- not a list',
      '+ not a list',
      '> not a quote',
      '---',
      '===',
      '$$ not block math',
      '$$x$$ typed literally',
      'a $$ b mid-line',
      'It costs $5 and $10 per seat.',
      'Formula $x$ typed literally',
      'snake_case_name and _leading underscore',
      'array[0] and dict["k"]',
      '[decision] tagged text',
      '[link text](not-a-link)',
      '[ ] fake checkbox',
      '[[not a wikilink]]',
      '![[not-an-embed.png]]',
      'C:\\Users\\me and \\* star',
      'about ~5 minutes',
      '~~not struck~~',
      'a * b * c',
      '`not code`',
      '<mark data-c="c1">fake</mark>',
      '<b>not html</b> & &amp; literal',
      '<details>',
      '</details>',
    ]
    const paragraphDoc = (text) => ({
      type: 'doc',
      content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
    })
    const textOf = (node) => node.text ?? (node.content ?? []).map(textOf).join('')

    it.each(literals)('%s', (text) => {
      const markdown = codec.serialize(paragraphDoc(text))
      const reparsed = codec.parse(markdown)
      expect(reparsed.content).toHaveLength(1)
      expect(reparsed.content[0].type).toBe('paragraph')
      expect(textOf(reparsed)).toBe(text)
      expect(roundTrip(markdown)).toBe(markdown)
    })

    it('block lookalike after a hard break', () => {
      const doc = {
        type: 'doc',
        content: [
          {
            type: 'paragraph',
            content: [
              { type: 'text', text: 'First line' },
              { type: 'hardBreak' },
              { type: 'text', text: '# second line' },
            ],
          },
        ],
      }
      const markdown = codec.serialize(doc)
      expect(codec.parse(markdown)).toEqual(doc)
    })
  })
})

// The web view hands the editor what the WASM codec reads and saves what the editor holds, so
// each fixture must read as the JS codec reads it and save from the editor's JSON unchanged.
describe('the WASM codec matches the JS codec through the editor', () => {
  const js = new MarkdownCodec()
  const fixtures = readdirSync(FIXTURES_DIR).filter((name) => name.endsWith('.md'))

  it.each(fixtures)('%s', (name) => {
    const markdown = readFileSync(join(FIXTURES_DIR, name), 'utf8')
    expect(wasmCodec.serialize(js.parse(markdown))).toBe(markdown)
    expect(js.serialize(wasmCodec.parse(markdown))).toBe(markdown)
  })
})

// Left first by an edit, a rule must not turn the text below it into frontmatter.
describe('a rule never opens a note as a fence', () => {
  it.each([
    ['JS', new MarkdownCodec()],
    ['WASM', wasmCodec],
  ])('%s codec', (_name, codec) => {
    const [text, ...rest] = codec.parse('a\n\n---\n\nid: b\n\n---\n').content
    expect(codec.serialize({ type: 'doc', content: rest })).toBe('***\n\nid: b\n\n---\n')
    const emptied = { type: 'doc', content: [{ type: text.type }, ...rest] }
    const markdown = codec.serialize(emptied)
    expect(markdown.split('\n')[0]).not.toBe('---')
    expect(codec.serialize(codec.parse(markdown))).toBe(markdown)
  })
})

// md-codec opens 100 containers inside each other and keeps deeper ones as source; the JS
// codec must read such files the same, or the editor and the vault disagree on save.
describe('both codecs stop nesting at 100 levels', () => {
  const js = new MarkdownCodec()
  const quotes = (levels) => `${'>'.repeat(levels)} x\n`
  const list = (levels, marker, indent) =>
    Array.from({ length: levels }, (_, i) => `${' '.repeat(indent * i)}${marker} x${i}\n`).join('')
  const depthOf = (node, type) =>
    Number(node.type === type) + Math.max(0, ...(node.content ?? []).map((n) => depthOf(n, type)))
  const lastText = (node) => node.text ?? lastText(node.content.at(-1))

  it.each([
    ['100 quotes', quotes(100), 'blockquote', 100, 'x'],
    ['101 quotes', quotes(101), 'blockquote', 100, '> x'],
    ['100 bullet items', list(100, '-', 2), 'bulletList', 100, 'x99'],
    ['101 bullet items', list(101, '-', 2), 'bulletList', 100, '- x100'],
  ])('%s', (_name, markdown, type, depth, text) => {
    const doc = wasmCodec.parse(markdown)
    expect(depthOf(doc, type)).toBe(depth)
    expect(lastText(doc)).toBe(text)
    expect(js.parse(markdown)).toEqual(doc)
    expect(js.serialize(doc)).toBe(wasmCodec.serialize(doc))
  })

  it('counts quotes and lists together', () => {
    const markdown = `${'> '.repeat(60)}${list(41, '-', 2).replaceAll('\n', `\n${'> '.repeat(60)}`)}`
    const doc = wasmCodec.parse(markdown)
    expect(depthOf(doc, 'blockquote') + depthOf(doc, 'bulletList')).toBe(100)
    expect(js.parse(markdown)).toEqual(doc)
  })

  // Letters tell opening marks from closing ones.
  it('100 levels of emphasis', () => {
    const nest = (levels) =>
      Array.from({ length: levels }).reduce(
        (inner, _, i) => (i % 2 ? `_a ${inner} a_` : `*a ${inner} a*`),
        'x',
      )
    const text = (doc) =>
      doc.content[0].content
        .map((node) => node.text)
        .join('')
        .replace(/[a ]/g, '')
    const kept = wasmCodec.parse(nest(100))
    expect(text(kept)).toBe('x')
    const doc = wasmCodec.parse(nest(103))
    expect(text(doc)).toBe('*_*x*_*')
    for (const each of [kept, doc]) {
      expect(js.serialize(each)).toBe(wasmCodec.serialize(each))
      expect(text(wasmCodec.parse(wasmCodec.serialize(each)))).toBe(text(each))
    }
    expect(js.parse(nest(100))).toEqual(kept)
    expect(js.parse(nest(103))).toEqual(doc)
  })

  // The unquoted lines after a quote go on in its innermost text.
  it.each([
    ['quotes', '> ', 130],
    ['lists in quotes', '> - ', 70],
    ['quotes in lists', '- > ', 70],
    ['tasks in quotes', '> - [ ] ', 70],
  ])('%s with lines on each level', (_name, marker, levels) => {
    const line = (_, i) => `${marker.repeat(levels - i)}x${i}\n`
    const markdown = `${marker.repeat(levels)}a\nb\n\n${Array.from({ length: 12 }, line).join('')}`
    const doc = wasmCodec.parse(markdown)
    expect(js.parse(markdown)).toEqual(doc)
    const saved = wasmCodec.serialize(doc)
    expect(js.serialize(doc)).toBe(saved)
    expect(js.serialize(js.parse(saved))).toBe(saved)
    expect(saved.replace(/&\w+;|[^a-z0-9]/g, '')).toBe(markdown.replace(/[^a-z0-9]/g, ''))
  })

  it('keeps what is deeper as a source block', () => {
    const quote = '> '.repeat(100)
    const markdown = `${quote}> x\n${quote}> y\n`
    const doc = wasmCodec.parse(markdown)
    expect(depthOf(doc, 'codeBlock')).toBe(1)
    expect(lastText(doc)).toBe('> x\n> y')
    expect(js.parse(markdown)).toEqual(doc)
    const saved = js.serialize(doc)
    expect(wasmCodec.serialize(doc)).toBe(saved)
    expect(js.parse(saved)).toEqual(doc)
  })

  // Upstream's ordered and task list tokenizers nest items themselves, not through the lexer.
  it.todo('101 ordered or task list items: the JS codec still opens the 101st list')
})

// md-codec's bounds, so that no small note takes minutes to read or grows without bound.
describe('both codecs bound what a note can cost', () => {
  const js = new MarkdownCodec()
  const widths = '<!-- column-widths: 60 -->\n'
  const address = `https://example.com/${'a'.repeat(9_980)}`
  const rows = (count) => `${'|b|\n'.repeat(count)}|${'c'.repeat(count)}|\n`

  // Each widths line once doubled the time.
  it.each([
    ['widths lines', widths.repeat(300)],
    ['widths lines above a table', `${widths.repeat(300)}| a |\n| --- |\n| b |\n`],
    ['widths lines between text', `${widths}a\n`.repeat(300)],
    ['a table of little padding', `|a|\n|-|\n${rows(20)}`],
    ['a table of much padding', `|a|\n|-|\n${rows(1_100)}`],
    ['a table short of many cells', `|${'a|'.repeat(400)}\n|${'-|'.repeat(400)}\n${rows(400)}`],
    ['references to a long definition', `${'[b] '.repeat(10)}\n\n[b]: ${address}\n`],
    ['few references to one', `${'[b] '.repeat(9)}\n\n[b]: ${address}\n`],
  ])('%s', (_name, markdown) => {
    const doc = wasmCodec.parse(markdown)
    expect(js.parse(markdown)).toEqual(doc)
    const saved = wasmCodec.serialize(doc)
    expect(js.serialize(doc)).toBe(saved)
    expect(js.serialize(js.parse(saved))).toBe(saved)
    expect(saved.length).toBeLessThan(200_000)
  })

  it('a long definition stays with its references', () => {
    const note = (uses) => `${'[b] '.repeat(uses).trim()}\n\n[b]: ${address}\n`
    expect(js.serialize(js.parse(note(10)))).toBe(note(10))
    expect(js.serialize(js.parse(note(9)))).not.toContain('[b]:')
  })
})
