// @vitest-environment jsdom
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { loadCodecFrom } from '../codec.js'
import { LinkApi } from '../linkApi.js'
import { LinkIdentity } from '../linkIdentity.js'
import { LinkView, TREE_TIMEOUT_MS } from '../LinkView.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// As main.jsx does before the link opens, from the built module on disk.
loadCodecFrom(readFileSync(join(import.meta.dirname, '../codec/md_codec_bg.wasm')))

const LINK = 'q4-plan-k7Hq2mXa9P'
const REVIEW = [
  '<!-- cortex-review:start -->',
  '## Agent Review',
  '',
  '### [c1] “the plan” (`mode: comment_only` · `status: open`)',
  '> **alice:** Is this final?',
  '> **Guest via link:** Not yet.',
  '<!-- cortex-review:end -->',
  '',
].join('\n')
const PAGES = {
  'plan.md': `---\ntitle: Q4 plan\n---\nThis is <mark data-c="c1">the plan</mark>.\n\nSee [[plan/budget]] and [[?Zk3q9TfLm2xa|Salary review]].\n\n${REVIEW}`,
  'plan/budget.md': 'Numbers.\n',
}
const TREE = {
  owner: 'Alice Moreau',
  rootPath: 'plan.md',
  pages: [
    { path: 'plan.md', title: 'Q4 plan', icon: null, parent: null },
    { path: 'plan/budget.md', title: 'Budget', icon: '💰', parent: 'plan.md' },
  ],
}

const json = (status, body) =>
  new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  })

let root, container, calls, routes, streams

// The link's live stream, driven by the test: `emit('change', data)` or `close()`.
class FakeEventSource {
  static CLOSED = 2
  readyState = 1
  listeners = {}
  constructor(url) {
    this.url = url
    streams.push(this)
  }
  addEventListener(type, listener) {
    this.listeners[type] = listener
  }
  emit(type, data) {
    this.listeners[type]?.({ data: JSON.stringify(data) })
  }
  close() {
    this.readyState = FakeEventSource.CLOSED
  }
}

// Answers each request from `routes`, `'METHOD path'` to a function of the request's URL and
// init; anything else is a 404.
function fetcher(url, init = {}) {
  const parsed = new URL(url, 'https://notes.example.com')
  calls.push({ method: init.method, path: parsed.pathname, query: parsed.searchParams, init })
  const route = routes[`${init.method} ${parsed.pathname.replace(`/s/${LINK}/`, '')}`]
  return Promise.resolve(route ? route(parsed, init) : json(404, { code: 'NOT_FOUND' }))
}

function serve({ level = 'read', locked = false } = {}) {
  let unlocked = !locked
  routes = {
    'POST unlock': (_url, init) => {
      if (JSON.parse(init.body).password !== 'correct horse battery') return json(401)
      unlocked = true
      return json(204)
    },
    'GET api/tree': () => (unlocked ? json(200, { ...TREE, level }) : json(401)),
    'GET api/page': (url) => {
      const path = url.searchParams.get('path')
      return PAGES[path] ? json(200, { path, text: PAGES[path], rev: `rev-${path}` }) : json(404)
    },
    'GET api/linked-from': () => json(200, []),
    'POST api/comments': () => json(200, null),
  }
}

async function render() {
  const api = new LinkApi(LINK, fetcher)
  const identity = new LinkIdentity(LINK, window.localStorage)
  await act(async () => root.render(<LinkView api={api} identity={identity} />))
  await settle()
}

// Lets fetches and the effects after them finish.
async function settle() {
  for (let i = 0; i < 5; i += 1) await act(async () => {})
}

const text = () => container.textContent
const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent.trim() === name)
const type = (input, value) => {
  const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), 'value').set
  setter.call(input, value)
  input.dispatchEvent(new Event('input', { bubbles: true }))
}

beforeEach(() => {
  calls = []
  streams = []
  vi.stubGlobal('EventSource', FakeEventSource)
  window.scrollTo = vi.fn()
  window.localStorage.clear()
  window.location.hash = ''
  document.title = 'Shared page · CortexMD'
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.unstubAllGlobals()
})

const treeLink = (name) =>
  [...container.querySelectorAll('aside nav[aria-label="Pages"] a')].find((each) =>
    each.textContent.includes(name),
  )
const press = (target, key, options = {}) =>
  target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...options }))

// Types `password` into the locked form and submits it.
async function submitPassword(password) {
  const field = container.querySelector('input[type="password"]')
  await act(async () => type(field, password))
  await act(async () => field.form.requestSubmit())
  await settle()
  return field
}

describe('LinkView', () => {
  it('says only that a link no longer works', async () => {
    routes = {}
    await render()
    expect(text()).toBe('This link no longer worksAsk whoever sent it for a new one.')
  })

  it('shows a locked link’s password form with no title or owner, then the view', async () => {
    serve({ locked: true })
    await render()
    expect(text()).toContain('Enter the password')
    expect(text()).not.toMatch(/Alice|Q4 plan/)

    const field = container.querySelector('input[type="password"]')
    await act(async () => type(field, 'wrong one'))
    await act(async () => field.form.requestSubmit())
    await settle()
    expect(text()).toContain('That password isn’t right.')
    expect(field.getAttribute('aria-invalid')).toBe('true')

    await act(async () => type(field, 'correct horse battery'))
    await act(async () => field.form.requestSubmit())
    await settle()
    expect(text()).toContain('Shared by Alice Moreau from CortexMD')
    expect(text()).toContain('Read only')
  })

  it('a right password that doesn’t open the page says why and can be tried again', async () => {
    serve({ locked: true })
    // The browser drops the session cookie: the tree read still answers locked.
    routes['GET api/tree'] = () => json(401)
    await render()

    const field = await submitPassword('correct horse battery')
    expect(text()).toContain('The password was right, but this browser didn’t keep the session.')
    expect(button('Open').disabled).toBe(false)
    expect(field.getAttribute('aria-invalid')).toBeNull()

    routes['GET api/tree'] = () => json(200, TREE)
    await act(async () => field.form.requestSubmit())
    await settle()
    expect(text()).toContain('Shared by Alice Moreau from CortexMD')
  })

  it('a password whose send fails says so and can be tried again', async () => {
    serve({ locked: true })
    routes['POST unlock'] = () => Promise.reject(new DOMException('aborted', 'AbortError'))
    await render()

    await submitPassword('correct horse battery')
    expect(text()).toContain('Couldn’t reach the server.')
    expect(button('Open').disabled).toBe(false)
  })

  it('a right password whose tree answer can’t be read says so and can be tried again', async () => {
    serve({ locked: true })
    await render()
    routes['GET api/tree'] = () => json(200, {})

    await submitPassword('correct horse battery')
    expect(text()).toContain('Couldn’t reach the server.')
    expect(button('Open').disabled).toBe(false)
  })

  it('a right password whose tree read fails offers to load it again', async () => {
    serve({ locked: true })
    await render()
    routes['GET api/tree'] = () => json(500)

    await submitPassword('correct horse battery')
    expect(text()).toContain('Couldn’t load this page')
    expect(button('Try again')).toBeDefined()
  })

  it('shows the shared page with its tree, links it shows, and No access for the rest', async () => {
    serve()
    await render()
    expect(container.querySelector('h1').textContent).toBe('Q4 plan')
    const links = [...container.querySelectorAll('.note-content a.wikilink')]
    expect(links.map((link) => link.textContent)).toEqual(['Budget', 'No access'])
    expect(text()).not.toContain('Salary')
    expect(container.querySelector('nav[aria-label="Pages"]').textContent).toContain('Budget')
  })

  it('shows links to other apps as text, with nothing to open', async () => {
    serve()
    const written = '[a](obsidian://x) <slack://y> ![b](file:///z) [c](java&#115;cript:x)'
    routes['GET api/page'] = () =>
      json(200, { path: 'plan.md', text: `${written} [d](https://x.y)\n`, rev: 'rev-1' })
    await render()
    const links = [...container.querySelectorAll('.note-content :is(a, img)')]
    expect(links.map((link) => link.getAttribute('href'))).toEqual(['https://x.y'])
    expect(container.querySelector('.note-content').textContent).toContain(written)
  })

  it('reads only on a read link: nothing to edit, make or bin', async () => {
    serve()
    await render()
    expect(container.querySelector('.note-content').getAttribute('contenteditable')).toBe('false')
    expect(button('New page')).toBeUndefined()
    expect(button('Move to Bin')).toBeUndefined()
  })

  it('edits on a write link, and bins any page but the shared one', async () => {
    serve({ level: 'write' })
    await render()
    expect(container.querySelector('.note-content').getAttribute('contenteditable')).toBe('true')
    expect(button('New page')).toBeDefined()
    expect(button('Move to Bin')).toBeUndefined()

    await act(async () => {
      window.location.hash = encodeURIComponent('plan/budget.md')
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })
    await settle()
    expect(container.querySelector('h1').textContent).toContain('Budget')
    expect(button('Move to Bin')).toBeDefined()
  })

  it('opens a page from the tree, in the address so Back returns', async () => {
    serve()
    await render()
    const tree = container.querySelector('aside nav[aria-label="Pages"]')
    const budget = [...tree.querySelectorAll('a')].find((each) =>
      each.textContent.includes('Budget'),
    )
    await act(async () => budget.click())
    await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
    await settle()
    expect(decodeURIComponent(window.location.hash)).toBe('#plan/budget.md')
    expect(container.querySelector('h1').textContent).toContain('Budget')
    expect(tree.querySelector('[aria-current="page"]').textContent).toContain('Budget')
  })

  describe('typing while a save is on its way', () => {
    const editorOf = () => container.querySelector('.note-content').editor
    // Types `added` right after `words`.
    const typeAfter = (words, added) =>
      act(async () => {
        const editor = editorOf()
        editor.state.doc.descendants((node, pos) => {
          if (node.text !== words) return
          editor.commands.insertContentAt(pos + words.length, added)
        })
      })
    const sentTexts = () =>
      calls.filter(({ method }) => method === 'PUT').map(({ init }) => JSON.parse(init.body))
    const untilSaves = (count) =>
      act(() => vi.waitFor(() => expect(sentTexts()).toHaveLength(count), { timeout: 3000 }))

    // Opens a page with no id, types `Hel` and stops at its save, whose answer `release` gives.
    async function saveHeld() {
      const { promise, resolve } = Promise.withResolvers()
      serve({ level: 'write' })
      routes['GET api/page'] = () => json(200, { path: 'plan.md', text: 'One.\n', rev: 'r1' })
      routes['PUT api/page'] = (_url, init) => {
        const { text, rev } = JSON.parse(init.body)
        if (rev !== 'r1') return json(200, { text, rev: 'r3' })
        return promise.then((change) => json(200, { text: change(text), rev: 'r2' }))
      }
      await render()
      await typeAfter('One.', '<p>Hel</p>')
      await untilSaves(1)
      return resolve
    }

    const answer = (text) =>
      `---\nid: a1\n---\n${text.replace('One.', 'Zero.\n\n<mark data-c="c1">One</mark>.')}\n${REVIEW}`
    const stored = `---\nid: a1\n---\nZero.\n\n<mark data-c="c1">One</mark>.\n\nHello\n\n${REVIEW}`

    it('keeps it once, with another person’s edit and comment', async () => {
      const release = await saveHeld()
      await typeAfter('Hel', 'lo')
      await act(async () => release(answer))
      await untilSaves(2)
      expect(sentTexts()[1]).toMatchObject({ rev: 'r2', text: stored })
      expect(button('Comments 1')).toBeTruthy()
    })

    it('keeps it once when the page is left before the answer', async () => {
      const release = await saveHeld()
      await typeAfter('Hel', 'lo')
      act(() => root.render(null))
      // Past the delay after which the editor goes.
      await new Promise((resolve) => setTimeout(resolve, 20))
      await act(async () => release(answer))
      await untilSaves(2)
      expect(sentTexts()[1]).toMatchObject({ rev: 'r2', text: stored })
    })
  })

  describe('what the server refuses', () => {
    const refused = (reason) =>
      json(400, { code: 'PATH_INVALID', message: `invalid path "plan.md": ${reason}` })
    const editorOf = () => container.querySelector('.note-content').editor
    const alerts = () => [...container.querySelectorAll('[role="alert"]')]
    const untilSaves = async (count) => {
      const saves = () => calls.filter(({ method }) => method === 'PUT')
      await act(() => vi.waitFor(() => expect(saves()).toHaveLength(count), { timeout: 3000 }))
      await settle()
    }

    it.each([
      [
        'its owner’s keys',
        () => refused("only its owner can change a page's id or write policy"),
        'Only the page’s owner',
      ],
      [
        'its comments hidden',
        () => refused("the page's text would take in its comments"),
        'would hide its comments',
      ],
      [
        'a hidden link lost',
        () => refused("a link to a page its owner hasn't shared would stop being a link there"),
        'would stop working where you put it. Leave a space',
      ],
      [
        'too large',
        () => new Response('length limit exceeded', { status: 413 }),
        'too large to save here',
      ],
      [
        'too slow to check',
        () => {
          const message = 'this page took too long to check for a guest to save; its owner can'
          return json(413, { code: 'TOO_LARGE', message })
        },
        'took too long to check this page',
      ],
    ])('says why a save can’t go through: %s', async (_name, refusal, words) => {
      serve({ level: 'write' })
      let answer = refusal
      routes['PUT api/page'] = (_url, init) => answer(init)
      await render()
      await act(async () => editorOf().commands.insertContentAt(1, 'Typed. '))
      await untilSaves(1)
      expect(text()).toContain('Not saved')
      expect(alerts()).toHaveLength(1)
      expect(alerts()[0].textContent).toContain(words)
      expect(text()).not.toContain('That name can’t be used')
      expect(button('Retry')).toBeUndefined()
      expect(editorOf().getText()).toContain('Typed. ')

      // The reason stays while the next try runs, and goes once one is stored.
      let store
      answer = (init) =>
        new Promise((resolve) => {
          const { text: sent } = JSON.parse(init.body)
          store = () => resolve(json(200, { text: sent, rev: 'r2' }))
        })
      await act(async () => editorOf().commands.insertContentAt(1, 'More. '))
      await untilSaves(2)
      expect(alerts()).toHaveLength(1)
      await act(async () => store())
      await settle()
      expect(text()).not.toContain('Not saved')
      expect(alerts()).toHaveLength(0)
      expect(editorOf().getText()).toContain('More. Typed. ')
    })

    it('still offers Retry for a save another try may get through', async () => {
      serve({ level: 'write' })
      routes['PUT api/page'] = () => json(500, { code: 'INTERNAL' })
      await render()
      await act(async () => editorOf().commands.insertContentAt(1, 'Typed. '))
      await untilSaves(1)
      expect(text()).toContain('Couldn’t save.')
      expect(button('Retry')).toBeDefined()
    })

    it('keeps the text of a page left before its save failed, until it is dismissed', async () => {
      const asks = () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
      serve({ level: 'write' })
      routes['PUT api/page'] = () => json(500, { code: 'INTERNAL' })
      await render()
      await act(async () => editorOf().commands.insertContentAt(1, 'Typed. '))
      await act(async () => treeLink('Budget').click())
      await untilSaves(1)
      expect(text()).toContain('Your last changes to “Q4 plan” weren’t saved')
      expect(container.querySelector('pre').textContent).toContain('Typed. This is')
      expect(asks()).toBe(true)
      await act(async () => button('Dismiss').click())
      expect(text()).not.toContain('weren’t saved')
      expect(asks()).toBe(false)
    })

    describe('text no save stored', () => {
      const asks = () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
      const notices = () => [...container.querySelectorAll('main section h2')]
      const follow = async (name) => {
        await act(async () => treeLink(name).click())
        await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
        await settle()
      }
      const type = (words) => act(async () => editorOf().commands.insertContentAt(1, words))
      // Saves as the server does without other changes.
      const store = (_url, init) => json(200, { text: JSON.parse(init.body).text, rev: 'r2' })

      it('stays through other saves until its page is saved with it', async () => {
        serve({ level: 'write' })
        routes['PUT api/page'] = () => json(500, { code: 'INTERNAL' })
        await render()
        await type('Typed. ')
        await follow('Budget')
        await untilSaves(1)
        expect(notices()).toHaveLength(1)

        // The same page saved without it, and another page with it.
        routes['PUT api/page'] = store
        await type('Typed. ')
        await untilSaves(2)
        await follow('Q4 plan')
        await type('Other. ')
        await untilSaves(3)
        expect(notices()).toHaveLength(1)
        expect(container.querySelector('pre').textContent).toContain('Typed. This is')

        await act(async () => editorOf().commands.deleteRange({ from: 1, to: 8 }))
        await type('Typed. ')
        await untilSaves(4)
        expect(notices()).toHaveLength(0)
        expect(asks()).toBe(false)
      })

      it('shows once after the link locks and opens again, until it is dismissed', async () => {
        serve({ level: 'write', locked: true })
        await render()
        await submitPassword('correct horse battery')
        routes['PUT api/page'] = () => json(401)
        await type('Typed. ')
        await untilSaves(1)
        expect(text()).toContain('Enter the password')
        expect(text()).not.toContain('Typed. ')

        await submitPassword('correct horse battery')
        expect(notices()).toHaveLength(1)
        await act(async () => button('Dismiss').click())
        await type('More. ')
        // Closing the page tried its save once more.
        await untilSaves(3)
        await submitPassword('correct horse battery')
        // Only the new text is back.
        expect(notices()).toHaveLength(1)
        expect(container.querySelector('pre').textContent).toContain('More. This is')
      })

      it('keeps the text of a conflict when another page is opened', async () => {
        serve({ level: 'write' })
        routes['PUT api/page'] = () => json(409, { code: 'CONFLICT', text: 'Theirs.\n', rev: 'r2' })
        await render()
        await type('Typed. ')
        await untilSaves(1)
        expect(notices()[0].textContent).toContain('Someone else changed this page')
        expect(editorOf().getText()).toBe('Theirs.')

        await follow('Budget')
        expect(notices()[0].textContent).toContain('Someone else changed “Q4 plan”')
        expect(container.querySelector('pre').textContent).toContain('Typed. This is')
        expect(asks()).toBe(true)
        await act(async () => button('Dismiss').click())
        expect(notices()).toHaveLength(0)
        expect(asks()).toBe(false)
      })
    })

    it('sends which of the places showing its words a comment is on', async () => {
      serve({ level: 'write' })
      const page = 'The plan is in [the plan](https://x.y).\n'
      routes['GET api/page'] = () => json(200, { path: 'plan.md', text: page, rev: 'r1' })
      routes['PUT api/page'] = (_url, init) =>
        json(200, { text: JSON.parse(init.body).text, rev: 'r2' })
      Range.prototype.getBoundingClientRect = () => new DOMRect()
      await render()
      await act(async () => {
        const linked = container.querySelector('.note-content a').firstChild
        document.getSelection().setBaseAndExtent(linked, 4, linked, 8)
        document.dispatchEvent(new Event('selectionchange'))
      })
      await act(async () => button('Comment').click())
      const field = container.querySelector('textarea[aria-label="New comment"]')
      await act(async () => type(field, 'This one'))
      // Typed before it is sent, so the place counts from the page as it is then.
      await act(async () => editorOf().commands.insertContentAt(1, 'A plan. '))
      await act(async () => field.form.requestSubmit())
      await settle()
      const sent = calls.filter((call) => call.path.endsWith('/api/comments')).at(-1)
      expect(JSON.parse(sent.init.body)).toMatchObject({
        anchor: 'plan',
        place: { nth: 2, of: 3 },
      })
      delete Range.prototype.getBoundingClientRect
    })

    it.each([
      ['a comment there would break a link', 'That passage cuts a link in two'],
      [
        'a link to a page its owner hasn’t shared would stop being a link there'.replace('’', "'"),
        'a link next to that passage would then stop working',
      ],
    ])('keeps a comment refused for another passage: %s', async (reason, message) => {
      serve({ level: 'comment' })
      const answers = [refused(reason), json(200, null)]
      routes['POST api/comments'] = () => answers.shift()
      Range.prototype.getBoundingClientRect = () => new DOMRect()
      const select = (words) =>
        act(async () => {
          const walker = document.createTreeWalker(container.querySelector('.note-content'), 4)
          while (!walker.nextNode()?.data?.includes(words)) if (!walker.currentNode) return
          const at = walker.currentNode.data.indexOf(words)
          document
            .getSelection()
            .setBaseAndExtent(walker.currentNode, at, walker.currentNode, at + words.length)
          document.dispatchEvent(new Event('selectionchange'))
        })
      const field = () => container.querySelector('textarea[aria-label="New comment"]')
      await render()
      await select('This is')
      await act(async () => button('Comment').click())
      await act(async () => type(field(), 'Which one?'))
      await act(async () => field().form.requestSubmit())
      await settle()
      expect(alerts()[0].textContent).toContain(message)
      expect(field().value).toBe('Which one?')

      await select('See')
      await act(async () => button('Comment').click())
      expect(alerts()).toHaveLength(0)
      expect(field().value).toBe('Which one?')
      await act(async () => field().form.requestSubmit())
      await settle()
      const sent = calls.filter((call) => call.path.endsWith('/api/comments')).at(-1)
      expect(JSON.parse(sent.init.body)).toMatchObject({ anchor: 'See', text: 'Which one?' })
      expect(field()).toBeNull()
      delete Range.prototype.getBoundingClientRect
    })

    it('tells a reader who can only comment to ask the owner', async () => {
      serve({ level: 'comment' })
      routes['POST api/comments'] = () =>
        refused("only its owner can change a page's id or write policy")
      await render()
      await act(async () => button('Comments 1').click())
      const reply = () => container.querySelector('aside[aria-label="Comments"] textarea')
      await act(async () => type(reply(), 'Final now.'))
      await act(async () => reply().form.requestSubmit())
      await settle()
      expect(alerts()[0].textContent).toContain('Ask the owner')
      expect(reply().value).toBe('Final now.')
    })
  })

  it('lists the comment threads and replies with this browser’s key and name', async () => {
    serve({ level: 'comment' })
    await render()
    await act(async () => button('Comments 1').click())
    const panel = container.querySelector('aside[aria-label="Comments"]')
    expect(panel.textContent).toContain('Is this final?')
    expect(panel.textContent).toContain('Not yet.')

    await act(async () => type(panel.querySelector('input[autocomplete="name"]'), 'Bob'))
    await act(async () => type(panel.querySelector('textarea'), 'Final now.'))
    await act(async () => panel.querySelector('textarea').form.requestSubmit())
    await settle()

    const sent = calls.find((call) => call.method === 'POST' && call.path.endsWith('/api/comments'))
    expect(sent.query.get('path')).toBe('plan.md')
    const body = JSON.parse(sent.init.body)
    expect(body).toMatchObject({
      op: 'reply',
      thread: 'c1',
      text: 'Final now.',
      displayName: 'Bob',
    })
    expect(body.authorKey).toMatch(/^[0-9a-f]{32}$/)
    expect(JSON.parse(window.localStorage.getItem(`cortexmd-link:${LINK}`))).toEqual({
      displayName: 'Bob',
      authorKey: body.authorKey,
    })
  })

  it('a typed reply survives closing and reopening the panel', async () => {
    serve({ level: 'comment' })
    await render()
    const panel = () => container.querySelector('aside[aria-label="Comments"]')
    await act(async () => button('Comments 1').click())
    await act(async () => type(panel().querySelector('input[autocomplete="name"]'), 'Bob'))
    await act(async () => type(panel().querySelector('textarea'), 'Half a thought'))
    await act(async () => press(panel().querySelector('textarea'), 'Escape'))
    expect(panel()).toBeNull()

    await act(async () => button('Comments 1').click())
    expect(panel().querySelector('textarea').value).toBe('Half a thought')
    expect(panel().querySelector('input[autocomplete="name"]').value).toBe('Bob')
  })

  it('keeps a reply whose send failed, and clears it once one succeeds', async () => {
    serve({ level: 'comment' })
    routes['POST api/comments'] = () => json(500, { code: 'INTERNAL' })
    await render()
    const panel = () => container.querySelector('aside[aria-label="Comments"]')
    await act(async () => button('Comments 1').click())
    await act(async () => type(panel().querySelector('textarea'), 'Final now.'))
    await act(async () => panel().querySelector('textarea').form.requestSubmit())
    await settle()
    expect(panel().querySelector('[role="alert"]')).not.toBeNull()
    await act(async () => button('Close').click())
    await act(async () => button('Comments 1').click())
    expect(panel().querySelector('textarea').value).toBe('Final now.')

    routes['POST api/comments'] = () => json(200, null)
    await act(async () => panel().querySelector('textarea').form.requestSubmit())
    await settle()
    expect(panel().querySelector('textarea').value).toBe('')
    await act(async () => button('Close').click())
    await act(async () => button('Comments 1').click())
    expect(panel().querySelector('textarea').value).toBe('')
  })

  it('Ctrl+Enter sends a comment', async () => {
    serve({ level: 'comment' })
    await render()
    await act(async () => button('Comments 1').click())
    const field = container.querySelector('aside[aria-label="Comments"] textarea')
    await act(async () => type(field, 'Final now.'))
    await act(async () => press(field, 'Enter', { ctrlKey: true }))
    await settle()
    const sent = calls.filter(
      (call) => call.method === 'POST' && call.path.endsWith('/api/comments'),
    )
    expect(sent.map((call) => JSON.parse(call.init.body).text)).toEqual(['Final now.'])
    expect(field.value).toBe('')
  })

  it('Cmd+Enter sends a comment', async () => {
    serve({ level: 'comment' })
    await render()
    await act(async () => button('Comments 1').click())
    const field = container.querySelector('aside[aria-label="Comments"] textarea')
    await act(async () => type(field, 'Final now.'))
    await act(async () => press(field, 'Enter', { metaKey: true }))
    await settle()
    expect(
      calls.some((call) => call.method === 'POST' && call.path.endsWith('/api/comments')),
    ).toBe(true)
  })

  it('does not send on Ctrl+Enter while an input method is composing, nor a blank one', async () => {
    serve({ level: 'comment' })
    await render()
    await act(async () => button('Comments 1').click())
    const field = container.querySelector('aside[aria-label="Comments"] textarea')
    await act(async () => press(field, 'Enter', { ctrlKey: true }))
    await act(async () => type(field, '日本'))
    await act(async () => press(field, 'Enter', { ctrlKey: true, isComposing: true }))
    await act(async () => press(field, 'Enter', { ctrlKey: true, keyCode: 229 }))
    await act(async () => press(field, 'Enter'))
    await settle()
    expect(
      calls.some((call) => call.method === 'POST' && call.path.endsWith('/api/comments')),
    ).toBe(false)
    expect(field.value).toBe('日本')
  })

  it('shows the comment limit near it, and sends a comment of exactly 20,000 characters', async () => {
    serve({ level: 'comment' })
    await render()
    await act(async () => button('Comments 1').click())
    const panel = container.querySelector('aside[aria-label="Comments"]')
    const field = panel.querySelector('textarea')
    await act(async () => type(field, 'a'.repeat(17999)))
    expect(panel.textContent).not.toContain('at most 20,000 characters')
    await act(async () => type(field, 'a'.repeat(18000)))
    expect(panel.textContent).toContain('Comments are at most 20,000 characters.18,000 / 20,000')
    await act(async () => type(field, `  ${'a'.repeat(20000)}  `))
    expect(panel.querySelector('[role="alert"]')).toBeNull()
    expect(field.getAttribute('aria-invalid')).toBeNull()
    await act(async () => press(field, 'Enter', { ctrlKey: true }))
    await settle()
    const sent = calls.filter(
      (call) => call.method === 'POST' && call.path.endsWith('/api/comments'),
    )
    expect(sent.map((call) => JSON.parse(call.init.body).text.length)).toEqual([20000])
  })

  it('flags a comment over 20,000 characters and does not send it', async () => {
    serve({ level: 'comment' })
    await render()
    await act(async () => button('Comments 1').click())
    const panel = container.querySelector('aside[aria-label="Comments"]')
    const field = panel.querySelector('textarea')
    // 20,001 characters, each two UTF-16 units: the server counts characters.
    await act(async () => type(field, '😀'.repeat(20001)))
    const alert = panel.querySelector('[role="alert"]')
    expect(alert.textContent).toBe('⚠ Too long to send. Comments are at most 20,000 characters.')
    expect(panel.textContent).toContain('20,001 / 20,000')
    expect(field.getAttribute('aria-invalid')).toBe('true')
    expect(document.getElementById(field.getAttribute('aria-describedby'))).toContain(alert)
    await act(async () => press(field, 'Enter', { ctrlKey: true }))
    await act(async () => button('Reply').click())
    await settle()
    expect(
      calls.some((call) => call.method === 'POST' && call.path.endsWith('/api/comments')),
    ).toBe(false)
    expect(document.activeElement).toBe(field)
    expect([...field.value].length).toBe(20001)
  })

  describe('own comments', () => {
    const KEY = 'ab'.repeat(16)
    const REVIEW_WITH_IDS = REVIEW.replace(
      'Not yet.',
      `Not yet.\n<!-- cortex-comment:${'1'.repeat(32)} -->\n> **Guest via link:** Not yet.\n<!-- cortex-comment:${'2'.repeat(32)} -->`,
    )
    const deletes = () => [
      ...container.querySelectorAll('aside [aria-label^="Delete your comment"]'),
    ]
    const asks = () => calls.filter((call) => call.path.endsWith('/api/comments/mine'))
    const openWith = async ({ level = 'comment', key = KEY, mine }) => {
      serve({ level })
      const page = { path: 'plan.md', text: PAGES['plan.md'].replace(REVIEW, REVIEW_WITH_IDS) }
      routes['GET api/page'] = () => json(200, { ...page, rev: 'r' })
      if (mine) routes['POST api/comments/mine'] = mine
      if (key) localStorage.setItem(`cortexmd-link:${LINK}`, JSON.stringify({ authorKey: key }))
      await render()
      await act(async () => button('Comments 1').click())
      await settle()
    }

    it('offers Delete only on the ids the server names, asking with the key in the body', async () => {
      await openWith({ mine: () => json(200, { ids: ['2'.repeat(32)] }) })
      expect(deletes()).toHaveLength(1)
      expect(deletes()[0].closest('li').previousSibling.textContent).toContain('Not yet.')
      expect(asks()).toHaveLength(1)
      expect(JSON.parse(asks()[0].init.body)).toEqual({ authorKey: KEY })
      expect(calls.every((call) => !`${call.path}?${call.query}`.includes(KEY))).toBe(true)
    })

    it.each([
      ['an old server', () => json(404)],
      ['a failing server', () => json(500, { code: 'INTERNAL' })],
      ['an answer of another shape', () => json(200, null)],
    ])('offers no Delete with %s', async (_name, mine) => {
      await openWith({ mine })
      expect(asks()).toHaveLength(1)
      expect(deletes()).toEqual([])
      expect(container.querySelector('[role="alert"]')).toBeNull()
    })

    it('asks nothing without a key or on a read link', async () => {
      await openWith({ key: null })
      expect(asks()).toEqual([])
      expect(localStorage.getItem(`cortexmd-link:${LINK}`)).toBeNull()
      act(() => root.unmount())
      root = createRoot(container)
      await openWith({ level: 'read' })
      expect(asks()).toEqual([])
      expect(deletes()).toEqual([])
    })

    it('a deleted comment goes at once, even when the page can’t be read again', async () => {
      await openWith({ mine: () => json(200, { ids: ['2'.repeat(32)] }) })
      routes['GET api/page'] = () => json(500, { code: 'INTERNAL' })
      routes['POST api/comments'] = () =>
        json(200, {
          id: 'c1',
          title: '“the plan”',
          comments: [{ id: '1'.repeat(32), writer: 'Guest via link', text: 'Not yet.' }],
        })
      await act(async () => deletes()[0].click())
      const confirm = container.querySelector('[role="alertdialog"] button[type="submit"]')
      await act(async () => confirm.click())
      await settle()
      const sent = calls.find((call) => call.path.endsWith('/api/comments'))
      expect(JSON.parse(sent.init.body)).toEqual({
        op: 'delete',
        thread: 'c1',
        commentId: '2'.repeat(32),
        authorKey: KEY,
      })
      expect(container.querySelector('[role="alertdialog"]')).toBeNull()
      expect(container.querySelectorAll('[data-thread] li')).toHaveLength(1)
      expect(deletes()).toEqual([])
    })
  })

  it('shows a page gone from the link as gone, keeping the view', async () => {
    serve()
    window.location.hash = encodeURIComponent('plan/budget.md')
    PAGES['plan/budget.md'] = undefined
    await render()
    expect(text()).toContain('This page isn’t here anymore')
    expect(text()).toContain('Shared by Alice Moreau')
    PAGES['plan/budget.md'] = 'Numbers.\n'
  })

  it('keeps the open page and its editor when a background tree read fails', async () => {
    serve({ level: 'write' })
    await render()
    const editor = container.querySelector('.note-content')
    routes['GET api/tree'] = () => json(503)
    await act(async () => streams[0].emit('change', { paths: ['plan/budget.md'] }))
    await settle()
    expect(editor.isConnected).toBe(true)
    expect(text()).not.toContain('Couldn’t load this page')
    expect(container.querySelector('[role="status"]').textContent).toContain(
      'Couldn’t refresh the page list.',
    )

    serve({ level: 'write' })
    await act(async () => button('Try again').click())
    await settle()
    expect(editor.isConnected).toBe(true)
    expect(text()).not.toContain('Couldn’t refresh')
  })

  it('an older tree answer that lands last is ignored', async () => {
    serve()
    await render()
    const answers = []
    routes['GET api/tree'] = () => new Promise((resolve) => answers.push(resolve))
    const withPage = (title) => ({
      ...TREE,
      level: 'read',
      pages: [...TREE.pages, { path: 'extra.md', title, icon: null, parent: 'plan.md' }],
    })
    await act(async () => streams[0].emit('change', { paths: ['plan.md'] }))
    await act(async () => streams[0].emit('change', { paths: ['plan.md'] }))
    await settle()
    expect(answers).toHaveLength(2)

    await act(async () => answers[1](json(200, withPage('Newer page'))))
    await settle()
    await act(async () => answers[0](json(200, withPage('Older page'))))
    await settle()
    expect(treeLink('Newer page')).toBeDefined()
    expect(treeLink('Older page')).toBeUndefined()
  })

  describe('a page made from New page', () => {
    const MADE = 'plan/notes.md'
    const withMade = () => ({
      ...TREE,
      level: 'write',
      pages: [...TREE.pages, { path: MADE, title: 'Meeting notes', icon: null, parent: 'plan.md' }],
    })

    // Makes "Meeting notes" below the open page through the New page dialog.
    async function makePage() {
      await act(async () => button('New page').click())
      await act(async () => type(document.querySelector('[role="dialog"] input'), 'Meeting notes'))
      await act(async () => button('Create page').click())
      await settle()
      await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
      await settle()
    }

    beforeEach(() => {
      serve({ level: 'write' })
      routes['POST api/page/create'] = () => json(200, { path: MADE })
      PAGES[MADE] = 'Agenda.\n'
    })
    afterEach(() => {
      delete PAGES[MADE]
    })

    it('opens even when the tree read after it fails', async () => {
      await render()
      routes['GET api/tree'] = () => json(503)
      await makePage()
      expect(decodeURIComponent(window.location.hash)).toBe(`#${MADE}`)
      expect(container.querySelector('h1').textContent).toBe('Meeting notes')
      expect(container.querySelector('.note-content').textContent).toBe('Agenda.')
      expect(treeLink('Meeting notes').getAttribute('aria-current')).toBe('page')
      expect(text()).toContain('Couldn’t refresh the page list.')
    })

    it('opens even when a newer tree read overtakes the one after it', async () => {
      await render()
      const answers = []
      routes['GET api/tree'] = () => new Promise((resolve) => answers.push(resolve))
      await act(async () => button('New page').click())
      await act(async () => type(document.querySelector('[role="dialog"] input'), 'Meeting notes'))
      await act(async () => button('Create page').click())
      await settle()
      await act(async () => streams[0].emit('change', { paths: [MADE] }))
      await settle()
      expect(answers).toHaveLength(2)

      // The first read answers from before the page, and is dropped for the newer one.
      await act(async () => answers[0](json(200, { ...TREE, level: 'write' })))
      await settle()
      await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
      await settle()
      expect(container.querySelector('h1').textContent).toBe('Meeting notes')

      await act(async () => answers[1](json(200, withMade())))
      await settle()
      expect(container.querySelector('h1').textContent).toBe('Meeting notes')
      expect(treeLink('Meeting notes')).toBeDefined()
    })

    it('opens from More, where a narrow bar keeps New page', async () => {
      let made = false
      routes['POST api/page/create'] = () => {
        made = true
        return json(200, { path: MADE })
      }
      routes['GET api/tree'] = () => json(200, made ? withMade() : { ...TREE, level: 'write' })
      await render()
      const more = button('More ▾')
      expect(more.getAttribute('aria-expanded')).toBe('false')
      await act(async () => more.click())
      const menu = document.querySelector('[role="menu"][aria-label="More page actions"]')
      expect(
        [...menu.querySelectorAll('[role="menuitem"]')].map((item) => item.textContent),
      ).toEqual(['New page'])
      await act(async () => menu.querySelector('[role="menuitem"]').click())
      expect(document.querySelector('[role="menu"]')).toBeNull()
      await act(async () => type(document.querySelector('[role="dialog"] input'), 'Meeting notes'))
      await act(async () => button('Create page').click())
      await settle()
      await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
      await settle()
      expect(container.querySelector('h1').textContent).toBe('Meeting notes')
      expect(document.activeElement).not.toBe(document.body)
    })
  })

  it('shows the whole of a long title on hover in the tree, the trail and search', async () => {
    const long = `Budget ${'and forecast '.repeat(16)}for Q4`.trim()
    serve()
    const answer = {
      ...TREE,
      pages: [
        TREE.pages[0],
        { ...TREE.pages[1], title: long },
        {
          path: 'plan/budget/march.md',
          title: 'March',
          icon: null,
          parent: 'plan/budget.md',
        },
      ],
    }
    routes['GET api/tree'] = () => json(200, { ...answer, level: 'read' })
    routes['GET api/search'] = () =>
      json(200, [{ path: 'plan/budget.md', title: long, snippet: 'Numbers.' }])
    PAGES['plan/budget/march.md'] = 'Spend.\n'
    window.location.hash = encodeURIComponent('plan/budget/march.md')
    await render()
    delete PAGES['plan/budget/march.md']

    expect(long.length).toBeGreaterThan(200)
    expect(treeLink('March').getAttribute('title')).toBe('March')
    expect(treeLink('Budget').getAttribute('title')).toBe(long)
    const trail = container.querySelector('nav[aria-label="Where this page is"]')
    expect([...trail.querySelectorAll('a')].map((crumb) => crumb.getAttribute('title'))).toEqual([
      'Q4 plan',
      long,
    ])

    await act(async () => type(container.querySelector('aside input[type="search"]'), 'numbers'))
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
    await settle()
    const hit = container.querySelector('aside a[href="#plan%2Fbudget.md"]')
    // The tooltip sits on the title alone, so the link's name isn't followed by it again.
    expect(hit.hasAttribute('title')).toBe(false)
    expect(hit.querySelector('[title]').getAttribute('title')).toBe(long)
    expect(hit.querySelector('[title]').textContent).toBe(long)
  })

  it('a tree read that never answers shows the failed view, which can load again', async () => {
    serve()
    routes['GET api/tree'] = () => new Promise(() => {})
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      await render()
      expect(text()).not.toContain('Couldn’t load this page')
      await act(async () => vi.advanceTimersByTimeAsync(TREE_TIMEOUT_MS))
      await settle()
    } finally {
      vi.useRealTimers()
    }
    expect(text()).toContain('Couldn’t load this page')

    serve()
    await act(async () => button('Try again').click())
    await settle()
    expect(text()).toContain('Shared by Alice Moreau from CortexMD')
  })

  it('a page read that never answers shows Try again, which opens it', async () => {
    serve()
    const page = routes['GET api/page']
    routes['GET api/page'] = () => new Promise(() => {})
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      await render()
      expect(text()).not.toContain('Couldn’t open this page')
      await act(async () => vi.advanceTimersByTimeAsync(TREE_TIMEOUT_MS))
      await settle()
    } finally {
      vi.useRealTimers()
    }
    expect(text()).toContain('Couldn’t open this page')

    routes['GET api/page'] = page
    await act(async () => button('Try again').click())
    await settle()
    expect(text()).not.toContain('Couldn’t open this page')
    expect(container.querySelector('[aria-label="Loading page"]')).toBeNull()
  })

  it('a search that never answers shows Try again', async () => {
    serve()
    routes['GET api/search'] = () => new Promise(() => {})
    await render()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      await act(async () => type(container.querySelector('aside input[type="search"]'), 'numbers'))
      await act(async () => vi.advanceTimersByTimeAsync(300 + TREE_TIMEOUT_MS))
      await settle()
    } finally {
      vi.useRealTimers()
    }
    expect(container.querySelector('aside [role="alert"]')).not.toBeNull()
    expect(button('Try again')).toBeDefined()
  })

  it('leaves the view when a background tree read finds the link locked', async () => {
    serve()
    await render()
    routes['GET api/tree'] = () => json(401)
    await act(async () => {
      streams[0].close()
      streams[0].listeners.error()
    })
    await settle()
    expect(text()).toContain('Enter the password')
  })

  it('leaves scroll and focus alone when the view first shows', async () => {
    serve()
    await render()
    expect(window.scrollTo).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(document.body)
  })

  it('opens another page at its top with focus on its title', async () => {
    serve()
    await render()
    await act(async () => treeLink('Budget').click())
    await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
    await settle()
    expect(window.scrollTo).toHaveBeenCalledWith(0, 0)
    expect(document.activeElement.tagName).toBe('H1')
    expect(document.activeElement.textContent).toContain('Budget')
  })

  it('holds focus in the Pages sheet, and Esc returns it to the Pages button', async () => {
    serve()
    await render()
    const opener = button('Pages')
    opener.focus()
    await act(async () => opener.click())
    const sheet = container.querySelector('[role="dialog"]')
    expect(sheet.getAttribute('aria-modal')).toBe('true')
    const title = document.getElementById(sheet.getAttribute('aria-labelledby'))
    expect(title.textContent).toBe('Pages')
    expect(document.activeElement.textContent).toBe('Close')

    const stops = [...sheet.querySelectorAll('button, a[href]')]
    stops.at(-1).focus()
    await act(async () => press(stops.at(-1), 'Tab'))
    expect(sheet.contains(document.activeElement)).toBe(true)
    await act(async () => press(document.activeElement, 'Tab', { shiftKey: true }))
    expect(document.activeElement).toBe(stops.at(-1))

    await act(async () => press(document.body, 'Escape'))
    expect(container.querySelector('[role="dialog"]')).toBeNull()
    expect(document.activeElement).toBe(opener)
  })

  it('closes the Pages sheet on opening a page, moving focus to it', async () => {
    serve()
    await render()
    await act(async () => button('Pages').click())
    const sheet = container.querySelector('[role="dialog"]')
    const budget = [...sheet.querySelectorAll('a')].find((each) =>
      each.textContent.includes('Budget'),
    )
    await act(async () => budget.click())
    await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
    await settle()
    expect(container.querySelector('[role="dialog"]')).toBeNull()
    expect(document.activeElement.textContent).toContain('Budget')
  })

  it('the phone sheet keeps the search after opening a result', async () => {
    serve()
    routes['GET api/search'] = () =>
      json(200, [{ path: 'plan/budget.md', title: 'Budget', snippet: 'Numbers.' }])
    await render()
    await act(async () => button('Search').click())
    let sheet = container.querySelector('[role="dialog"]')
    await act(async () => type(sheet.querySelector('input[type="search"]'), 'numbers'))
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
    await settle()
    const hit = [...sheet.querySelectorAll('a')].find((each) => each.textContent.includes('Budget'))
    await act(async () => hit.click())
    await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
    await settle()
    expect(container.querySelector('[role="dialog"]')).toBeNull()

    await act(async () => button('Search').click())
    sheet = container.querySelector('[role="dialog"]')
    expect(sheet.querySelector('input[type="search"]').value).toBe('numbers')
    expect(sheet.textContent).toContain('Numbers.')
    expect(sheet.querySelector('nav[aria-label="Pages"]')).toBeNull()
  })

  it('search Try again shows Searching and sends one request until the answer comes', async () => {
    serve()
    let answer = () => json(500, { code: 'INTERNAL' })
    routes['GET api/search'] = () => answer()
    await render()
    await act(async () => type(container.querySelector('aside input[type="search"]'), 'numbers'))
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
    await settle()
    const retry = button('Try again')
    expect(retry).toBeDefined()

    let reply
    answer = () => new Promise((resolve) => (reply = resolve))
    await act(async () => retry.click())
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
    await settle()
    const searches = () => calls.filter((call) => call.path.endsWith('api/search')).length
    expect(searches()).toBe(2)
    expect(button('Try again')).toBeUndefined()
    expect(container.querySelector('aside [role="alert"]')).toBeNull()
    expect(container.querySelector('aside').textContent).toContain('Searching…')

    await act(async () =>
      reply(json(200, [{ path: 'plan/budget.md', title: 'Budget', snippet: 'Numbers.' }])),
    )
    await settle()
    expect(container.querySelector('aside').textContent).toContain('Numbers.')
    expect(searches()).toBe(2)
  })

  it('a search with no hits names the query', async () => {
    serve()
    routes['GET api/search'] = () => json(200, [])
    await render()
    await act(async () => type(container.querySelector('aside input[type="search"]'), ' zebra '))
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
    await settle()
    expect(container.querySelector('aside').textContent).toContain('No pages match “zebra”')
  })

  it('clearing the query drops a late answer and shows the tree', async () => {
    serve()
    let reply
    routes['GET api/search'] = () => new Promise((resolve) => (reply = resolve))
    await render()
    const field = container.querySelector('aside input[type="search"]')
    await act(async () => type(field, 'numbers'))
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
    await settle()
    await act(async () => type(field, ''))
    await act(async () =>
      reply(json(200, [{ path: 'plan/budget.md', title: 'Budget', snippet: 'Numbers.' }])),
    )
    await settle()
    expect(container.querySelector('aside').textContent).not.toContain('Numbers.')
    expect(treeLink('Budget')).toBeDefined()
  })

  it('a malformed hash at load shows the root page', async () => {
    serve()
    window.location.hash = '#%'
    await render()
    expect(container.querySelector('h1')?.textContent).toBeTruthy()
    expect(text()).not.toContain('Couldn’t open this page')
    expect(treeLink('Q4 plan')?.getAttribute('aria-current')).toBe('page')
  })

  it('the phone sheet keeps folded sections', async () => {
    serve()
    await render()
    const collapse = () =>
      container.querySelector('[role="dialog"] button[aria-label="Collapse Q4 plan"]')
    await act(async () => button('Pages').click())
    await act(async () => collapse().click())
    await act(async () => button('Close').click())

    await act(async () => button('Pages').click())
    const sheet = container.querySelector('[role="dialog"]')
    expect(collapse()).toBeNull()
    expect(sheet.querySelector('button[aria-label="Expand Q4 plan"]')).not.toBeNull()
    expect(sheet.textContent).not.toContain('Budget')
  })

  it('names the open page in the tab, and only the shell once the link locks', async () => {
    serve()
    await render()
    expect(document.title).toBe('Q4 plan · CortexMD')

    await act(async () => treeLink('Budget').click())
    await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
    await settle()
    expect(document.title).toBe('Budget · CortexMD')

    routes['GET api/tree'] = () => json(401)
    await act(async () => {
      streams[0].close()
      streams[0].listeners.error()
    })
    await settle()
    expect(document.title).toBe('Shared page · CortexMD')
  })

  it('hides Comments on a read link with no threads, and keeps it where one can comment', async () => {
    serve()
    window.location.hash = encodeURIComponent('plan/budget.md')
    await render()
    expect(container.querySelector('h1').textContent).toContain('Budget')
    expect(button('Comments')).toBeUndefined()

    act(() => root.unmount())
    root = createRoot(container)
    serve({ level: 'comment' })
    await render()
    expect(button('Comments')).toBeDefined()
  })

  it('moves focus into the comments panel, and Esc from anywhere returns it', async () => {
    serve()
    await render()
    const opener = button('Comments 1')
    opener.focus()
    await act(async () => opener.click())
    const panel = container.querySelector('aside[aria-label="Comments"]')
    expect(document.activeElement.tagName).toBe('H2')
    expect(panel.contains(document.activeElement)).toBe(true)

    await act(async () => press(document.body, 'Escape'))
    expect(container.querySelector('aside[aria-label="Comments"]')).toBeNull()
    expect(document.activeElement).toBe(opener)
  })

  it('closes only the newest of the comments panel and the Pages sheet on Esc', async () => {
    serve()
    await render()
    await act(async () => button('Comments 1').click())
    await act(async () => button('Pages').click())
    await act(async () => press(document.body, 'Escape'))
    expect(container.querySelector('[role="dialog"]')).toBeNull()
    expect(container.querySelector('aside[aria-label="Comments"]')).not.toBeNull()
  })

  it('returns focus to Comments when the panel’s Close is pressed', async () => {
    serve()
    await render()
    await act(async () => button('Comments 1').click())
    const panel = container.querySelector('aside[aria-label="Comments"]')
    const close = [...panel.querySelectorAll('button')].find((each) => each.textContent === 'Close')
    await act(async () => close.click())
    expect(document.activeElement).toBe(button('Comments 1'))
  })

  it('makes the tree, the trail and page links real links to each page’s address', async () => {
    serve()
    window.location.hash = encodeURIComponent('plan/budget.md')
    await render()
    expect(treeLink('Budget').getAttribute('href')).toBe('#plan%2Fbudget.md')
    const trail = container.querySelector('nav[aria-label="Where this page is"]')
    const crumb = [...trail.querySelectorAll('a')].find((each) => each.textContent === 'Q4 plan')
    expect(crumb.getAttribute('href')).toBe('#plan.md')

    await act(async () => crumb.click())
    await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
    await settle()
    const links = [...container.querySelectorAll('.wikilink')]
    const budget = links.find((each) => each.textContent === 'Budget')
    const noAccess = links.find((each) => each.textContent === 'No access')
    expect(budget.getAttribute('href')).toBe('#plan%2Fbudget.md')
    expect(noAccess.hasAttribute('href')).toBe(false)
  })

  it('opens a page link in place on a plain click, leaving other clicks to the browser', async () => {
    serve()
    await render()
    const plain = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0 })
    await act(async () => treeLink('Budget').dispatchEvent(plain))
    expect(plain.defaultPrevented).toBe(true)
    expect(decodeURIComponent(window.location.hash)).toBe('#plan/budget.md')

    window.location.hash = ''
    const ctrl = new MouseEvent('click', {
      bubbles: true,
      cancelable: true,
      button: 0,
      ctrlKey: true,
    })
    // Notes whether the view held the click back, then stops jsdom following the link.
    let heldBack
    const note = (event) => {
      heldBack = event.defaultPrevented
      event.preventDefault()
    }
    window.addEventListener('click', note, { once: true })
    await act(async () => treeLink('Budget').dispatchEvent(ctrl))
    expect(heldBack).toBe(false)
    expect(window.location.hash).toBe('')
  })

  it('copies the open page’s address and says so, then clears the note', async () => {
    serve()
    window.location.hash = encodeURIComponent('plan/budget.md')
    await render()
    const writeText = vi.fn(() => Promise.resolve())
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      await act(async () => button('Copy link✓ Copied').click())
      expect(writeText).toHaveBeenCalledWith(window.location.href)
      expect(window.location.href).toContain('#plan%2Fbudget.md')
      const status = [...container.querySelectorAll('[role="status"]')]
      expect(status.some((each) => each.textContent === 'Link to this page copied')).toBe(true)
      await act(async () => vi.advanceTimersByTime(2000))
      expect(text()).not.toContain('Link to this page copied')
    } finally {
      vi.useRealTimers()
    }
  })

  it('copies through the older copy command where the Clipboard API is missing', async () => {
    serve()
    await render()
    vi.stubGlobal('navigator', { ...navigator, clipboard: undefined })
    document.execCommand = vi.fn(() => true)
    await act(async () => button('Copy link✓ Copied').click())
    expect(document.execCommand).toHaveBeenCalledWith('copy')
    expect(text()).toContain('Link to this page copied')
    expect(container.querySelector('textarea[readonly]')).toBeNull()
  })

  it('says to use the address bar when nothing can copy', async () => {
    serve()
    await render()
    vi.stubGlobal('navigator', { ...navigator, clipboard: undefined })
    document.execCommand = vi.fn(() => false)
    await act(async () => button('Copy link✓ Copied').click())
    expect(container.querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t copy the link. Copy it from the address bar instead.',
    )
    expect(text()).not.toContain('Link to this page copied')
  })

  it('starts with a Skip to page control that moves focus to the page', async () => {
    serve()
    await render()
    const first = container.querySelector('button, a[href], input, textarea, [tabindex="0"]')
    expect(first.textContent).toBe('Skip to page')
    await act(async () => first.click())
    expect(document.activeElement.tagName).toBe('MAIN')
  })

  describe('On this page', () => {
    const OUTLINED = '## Goals\n\nText.\n\n### Hiring\n\nText.\n\n## Risks\n\nText.\n'
    let scrolled

    // The shared page with three headings; Budget keeps one paragraph and none.
    function serveOutlined(level) {
      serve({ level })
      const read = routes['GET api/page']
      routes['GET api/page'] = (url) =>
        url.searchParams.get('path') === 'plan.md'
          ? json(200, { path: 'plan.md', text: OUTLINED, rev: 'rev-1' })
          : read(url)
      scrolled = vi.fn()
      Element.prototype.scrollIntoView = scrolled
    }

    afterEach(() => {
      delete Element.prototype.scrollIntoView
    })

    const outline = (scope) => scope.querySelector('nav[aria-labelledby]')
    const entry = (scope, name) =>
      [...outline(scope).querySelectorAll('button')].find((each) => each.textContent === name)
    const pageHeading = (name) =>
      [...container.querySelectorAll('.note-content h2, .note-content h3')].find(
        (each) => each.textContent === name,
      )

    it('lists the page’s headings beside it, and none on a page without', async () => {
      serveOutlined('read')
      await render()
      const aside = container.querySelector('aside')
      expect([...outline(aside).querySelectorAll('button')].map((b) => b.textContent)).toEqual([
        'Goals',
        'Hiring',
        'Risks',
      ])

      await act(async () => treeLink('Budget').click())
      await act(async () => window.dispatchEvent(new HashChangeEvent('hashchange')))
      await settle()
      expect(outline(aside)).toBeNull()
    })

    it('scrolls to the heading clicked on a read link and moves focus to it', async () => {
      serveOutlined('read')
      await render()
      await act(async () => entry(container.querySelector('aside'), 'Hiring').click())
      expect(scrolled.mock.contexts).toEqual([pageHeading('Hiring')])
      expect(document.activeElement).toBe(pageHeading('Hiring'))
    })

    it('puts the caret in the heading clicked on a write link', async () => {
      serveOutlined('write')
      await render()
      await act(async () => entry(container.querySelector('aside'), 'Risks').click())
      // The editor takes focus on the next frame.
      await act(() => new Promise((done) => requestAnimationFrame(done)))
      expect(scrolled.mock.contexts).toEqual([pageHeading('Risks')])
      expect(document.activeElement).toBe(container.querySelector('.note-content'))
      expect(pageHeading('Risks').contains(window.getSelection().anchorNode)).toBe(true)
    })

    it('lists them in the Pages sheet too, which closes on going to one', async () => {
      serveOutlined('read')
      await render()
      await act(async () => button('Pages').click())
      const sheet = container.querySelector('[role="dialog"]')
      await act(async () => entry(sheet, 'Risks').click())
      expect(container.querySelector('[role="dialog"]')).toBeNull()
      expect(scrolled.mock.contexts).toEqual([pageHeading('Risks')])
      expect(document.activeElement).toBe(pageHeading('Risks'))
    })
  })

  describe('the page behind an overlay', () => {
    const styles = () => ({
      html: document.documentElement.style.overflow,
      body: document.body.style.overflow,
    })

    afterEach(() => {
      document.body.style.overflow = ''
    })

    it('doesn’t scroll while the Pages sheet is open, then keeps its own style again', async () => {
      serve()
      document.body.style.overflow = 'scroll'
      await render()
      await act(async () => button('Pages').click())
      expect(styles()).toEqual({ html: 'hidden', body: 'hidden' })
      expect(document.documentElement.style.overscrollBehavior).toBe('none')

      await act(async () => press(document.body, 'Escape'))
      expect(styles()).toEqual({ html: '', body: 'scroll' })
      expect(document.documentElement.style.overscrollBehavior).toBe('')
    })

    it('doesn’t scroll while a dialog is open, and scrolls again on Cancel', async () => {
      serve({ level: 'write' })
      await render()
      await act(async () => button('New page').click())
      expect(container.querySelector('[role="dialog"]')).not.toBeNull()
      expect(styles()).toEqual({ html: 'hidden', body: 'hidden' })

      await act(async () => button('Cancel').click())
      expect(container.querySelector('[role="dialog"]')).toBeNull()
      expect(styles()).toEqual({ html: '', body: '' })
    })

    it('closes the Pages sheet, unlocking the page, once the window is wide', async () => {
      const wide = { matches: false, listeners: [] }
      wide.addEventListener = (_, listener) => wide.listeners.push(listener)
      wide.removeEventListener = (_, listener) =>
        wide.listeners.splice(wide.listeners.indexOf(listener), 1)
      window.matchMedia = vi.fn(() => wide)
      try {
        serve()
        await render()
        await act(async () => button('Pages').click())
        expect(styles().body).toBe('hidden')

        wide.matches = true
        await act(async () => wide.listeners.forEach((listener) => listener({ matches: true })))
        expect(container.querySelector('[role="dialog"]')).toBeNull()
        expect(styles()).toEqual({ html: '', body: '' })
        expect(wide.listeners).toEqual([])
      } finally {
        delete window.matchMedia
      }
    })
  })

  describe('"/" for search', () => {
    // A screen as wide as the aside's, or a phone's.
    const screen = (wide) => {
      window.matchMedia = vi.fn(() => ({
        matches: wide,
        addEventListener() {},
        removeEventListener() {},
      }))
    }
    const asideSearch = () => container.querySelector('aside input[type="search"]')
    const slash = (target, options) => {
      const event = new KeyboardEvent('keydown', {
        key: '/',
        bubbles: true,
        cancelable: true,
        ...options,
      })
      target.dispatchEvent(event)
      return event
    }

    afterEach(() => {
      delete window.matchMedia
    })

    it('says so on the search field', async () => {
      serve()
      await render()
      expect(asideSearch().getAttribute('aria-keyshortcuts')).toBe('/')
    })

    it('focuses the aside’s search on a wide screen, typing no "/"', async () => {
      screen(true)
      serve()
      await render()
      let event
      await act(async () => (event = slash(document.body)))
      expect(document.activeElement).toBe(asideSearch())
      expect(event.defaultPrevented).toBe(true)
    })

    it('works with Shift, which some keyboards need for "/"', async () => {
      screen(true)
      serve()
      await render()
      await act(async () => slash(document.body, { shiftKey: true }))
      expect(document.activeElement).toBe(asideSearch())
    })

    it('opens the sheet’s search on a phone', async () => {
      screen(false)
      serve()
      await render()
      await act(async () => slash(document.body))
      await act(() => new Promise((resolve) => requestAnimationFrame(resolve)))
      const sheet = container.querySelector('[role="dialog"]')
      expect(document.activeElement).toBe(sheet.querySelector('input[type="search"]'))
    })

    it('reaches the read-only page text, which isn’t a field', async () => {
      screen(true)
      serve()
      await render()
      await act(async () => slash(container.querySelector('.note-content')))
      expect(document.activeElement).toBe(asideSearch())
    })

    for (const modifier of ['ctrlKey', 'metaKey', 'altKey']) {
      it(`leaves "/" with ${modifier} alone`, async () => {
        screen(true)
        serve()
        await render()
        let event
        await act(async () => (event = slash(document.body, { [modifier]: true })))
        expect(document.activeElement).toBe(document.body)
        expect(event.defaultPrevented).toBe(false)
      })
    }

    it('types a "/" in the editor of a write link', async () => {
      screen(true)
      serve({ level: 'write' })
      await render()
      const editor = container.querySelector('.note-content')
      editor.focus()
      // The editor measures the caret on a key, which jsdom can't lay out.
      const rects = { getClientRects: () => [], getBoundingClientRect: () => new DOMRect() }
      Object.assign(Range.prototype, rects)
      try {
        let event
        await act(async () => (event = slash(editor)))
        expect(event.defaultPrevented).toBe(false)
        expect(document.activeElement).not.toBe(asideSearch())
      } finally {
        delete Range.prototype.getClientRects
        delete Range.prototype.getBoundingClientRect
      }
    })

    it('types a "/" in the comment box', async () => {
      screen(true)
      serve({ level: 'comment' })
      await render()
      await act(async () => button('Comments 1').click())
      const field = container.querySelector('aside[aria-label="Comments"] textarea')
      field.focus()
      let event
      await act(async () => (event = slash(field)))
      expect(event.defaultPrevented).toBe(false)
      expect(document.activeElement).toBe(field)
    })

    it('leaves a dialog over the page alone', async () => {
      screen(true)
      serve({ level: 'write' })
      await render()
      await act(async () => button('New page').click())
      const cancel = button('Cancel')
      cancel.focus()
      let event
      await act(async () => (event = slash(cancel)))
      expect(event.defaultPrevented).toBe(false)
      expect(document.activeElement).toBe(cancel)
    })
  })
})
