// The real App in jsdom on a generated vault, with Tauri's IPC and events mocked, driven
// through the interactions docs/05 §6 budgets. Import `./recorder.js` before this module.
import { emit } from '@tauri-apps/api/event'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { Profiler, act } from 'react'
import { createRoot } from 'react-dom/client'
import { vi } from 'vitest'
import { App } from '../../src/App.jsx'
import { vaultPages } from '../vaultTree.js'
import { record } from './recorder.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

export const SPACE = 'team'
const SPACE_PAGES = 20
const SERVER_PAGES = 20
const VAULT = { root: '/bench/Notes', name: 'Notes' }
const BODY = Array.from(
  { length: 30 },
  (_, index) => `Paragraph ${index} with some words to select and format.`,
).join('\n\n')

// jsdom has no layout: zero-size rectangles everywhere, and scrolling does nothing.
const NO_RECT = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
function stubLayout() {
  Element.prototype.scrollIntoView = () => {}
  window.scrollBy = () => {}
  Range.prototype.getClientRects = () => [NO_RECT]
  Range.prototype.getBoundingClientRect = () => NO_RECT
  document.elementFromPoint ??= () => null
}

// The pages: `count` generated on Local, a few on Server and in space `SPACE`.
export function benchPages(count) {
  const local = vaultPages(count)
  const server = vaultPages(SERVER_PAGES, 7).map((item) => ({
    ...item,
    path: `server:${item.path}`,
  }))
  const space = vaultPages(SPACE_PAGES, 11).map((item) => ({
    ...item,
    path: `space:${SPACE}:${item.path}`,
  }))
  return [...server, ...space, ...local]
}

// Answers the commands App sends at launch and on the measured interactions; each list is
// a fresh copy, as the backend sends one. Others fail.
function answer(items) {
  return (command, args) => {
    switch (command) {
      case 'list_notes':
        return structuredClone(items)
      case 'read_note': {
        const title = items.find((item) => item.path === args.path)?.title ?? 'Untitled'
        return { body: BODY, properties: { title }, rev: `r:${args.path}` }
      }
      case 'server_info':
        return { active: true }
      case 'server_status':
        return { state: 'idle', reach: 'online', lastSynced: 1_700_000_000 }
      case 'list_spaces':
        return [{ slug: SPACE, name: 'Team', role: 'editor', archived: false }]
      case 'server_me':
        return { user: 'me', name: 'Me', guest: false }
      case 'github_info':
        return { token: 'none', repos: [], agentRepos: [] }
      case 'github_admin_info':
        return { token: 'none' }
      case 'space_presence':
      case 'linked_from':
      case 'search_notes':
        return []
      case 'page_info':
        return { modified: 0, words: 300 }
      case 'note_history':
        return { current: null, entries: [] }
      case 'agent_access_info':
        return { enabled: false, port: 7777, token: null }
      // Settings' other sections show their error state, as with no server to ask.
      default:
        throw new Error(`${command} is not answered in the bench`)
    }
  }
}

// Lets promises and zero-delay timers run, inside act.
export const settle = () => act(() => vi.advanceTimersByTimeAsync(0))

// Mounts App on `items` with the first Local page open, and returns the harness:
// - `measure(run)`: runs `run` in act and settles; resolves to `{ commits, components,
//   renderMs }`, `renderMs` the Profiler's actual render time summed over the commits.
// - `idle()`: runs out pending timers (saves, folds) unmeasured.
// - `editor`, `container`, `items`, `unmount()`.
export async function mountApp(items) {
  stubLayout()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  localStorage.clear()
  mockIPC(answer(items), { shouldMockEvents: true })
  const container = document.body.appendChild(document.createElement('div'))
  const root = createRoot(container)
  let renderMs = 0
  const onRender = (_id, _phase, actualDuration) => {
    renderMs += actualDuration
  }
  const entry = items.find((item) => !item.path.includes(':'))
  const note = answer(items)('read_note', { path: entry.path })
  await act(async () =>
    root.render(
      <Profiler id="app" onRender={onRender}>
        <App vault={VAULT} initial={{ items, last: { entry, note } }} />
      </Profiler>,
    ),
  )
  await settle()
  await settle()

  return {
    container,
    items,
    get editor() {
      return container.querySelector('.note-content')?.editor ?? null
    },
    async measure(run) {
      renderMs = 0
      const recording = record()
      await act(run)
      await settle()
      const { commits, components } = recording.stop()
      return { commits, components, renderMs }
    },
    async idle() {
      await act(() => vi.advanceTimersByTimeAsync(5_000))
    },
    async unmount() {
      act(() => root.unmount())
      // Listeners stop once their promises settle, before the mock goes.
      await settle()
      container.remove()
      clearMocks()
      vi.useRealTimers()
    },
  }
}

// The interactions measured, each `{ name, prepare?, run, after? }` on a mounted harness `h`;
// `prepare` and `after` run unmeasured (opening what is measured, closing it again).
const click = (element) => element.dispatchEvent(new MouseEvent('click', { bubbles: true }))
const key = (target, init) =>
  target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }))
const find = (h, selector) => {
  const element = h.container.querySelector(selector) ?? document.querySelector(selector)
  if (!element) throw new Error(`Nothing matches ${selector}`)
  return element
}
// A shown sidebar row other than the open page, on Local.
const otherRow = (h) =>
  [...h.container.querySelectorAll('nav [data-side="local"] button[data-note-link]')].find(
    (button) => !button.closest('[inert]') && button.getAttribute('aria-current') !== 'page',
  )

export const INTERACTIONS = [
  {
    name: 'Page switch (sidebar row)',
    run: (h) => click(otherRow(h)),
  },
  {
    name: 'Tab switch',
    // A second tab, opened in the background with Ctrl+click.
    prepare: (h) =>
      otherRow(h).dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true })),
    run: (h) => click(h.container.querySelector('[role="tab"][aria-selected="false"]')),
  },
  {
    name: 'Command palette open',
    run: () => key(window, { key: 'k', code: 'KeyK', ctrlKey: true }),
    after: () => key(document.activeElement ?? window, { key: 'Escape' }),
  },
  {
    name: 'Page ⋯ menu open',
    run: (h) => click(find(h, 'button[aria-label="Page options"]')),
    after: () => key(document.activeElement ?? window, { key: 'Escape' }),
  },
  {
    name: 'Slash menu open',
    // The menu opens on a slash after a space.
    prepare: (h) => h.editor.chain().focus('end').insertContent(' ').run(),
    run: (h) => h.editor.commands.insertContent('/'),
    after: (h) => h.editor.commands.undo(),
  },
  {
    name: 'Sheet open (History)',
    run: (h) =>
      click(
        [...h.container.querySelectorAll('button')].find((each) => each.textContent === 'History'),
      ),
    after: () => key(document.activeElement ?? window, { key: 'Escape' }),
  },
  {
    name: 'Settings open',
    run: (h) =>
      click(
        [...h.container.querySelectorAll('nav button')].find((b) => b.textContent === 'Settings'),
      ),
    after: (h) => click(h.container.querySelector('[role="tab"][aria-selected="false"]')),
  },
  {
    name: 'Selection change (toolbar)',
    prepare: (h) => h.editor.commands.focus('start'),
    run: (h) => h.editor.commands.setTextSelection({ from: 2, to: 12 }),
    after: (h) => h.editor.commands.setTextSelection(2),
  },
  {
    name: 'Keystroke in the editor',
    prepare: (h) => h.editor.commands.focus('end'),
    run: (h) => h.editor.commands.insertContent('x'),
  },
  {
    name: 'Sidebar expand',
    run: (h) => click(find(h, 'nav [data-side="local"] button[aria-label^="Show pages inside"]')),
  },
  {
    name: 'Sidebar collapse',
    run: (h) => click(find(h, 'nav [data-side="local"] button[aria-label^="Hide pages inside"]')),
  },
  {
    name: 'Sync vault-changed event',
    run: () => emit('vault-changed', ['server:elsewhere.md']),
  },
  {
    name: 'Sync status event',
    run: () => emit('sync-status', { state: 'syncing', reach: 'online', lastSynced: 1 }),
  },
  {
    name: 'Presence event',
    // The space's last page, nested under others.
    run: (h) =>
      emit('presence', {
        slug: SPACE,
        path: presencePage(h.items).slice(`space:${SPACE}:`.length),
        users: [{ user: 'alice', name: 'Alice' }],
      }),
  },
]

// The page the presence event is about.
export const presencePage = (items) =>
  items.findLast((item) => item.path.startsWith(`space:${SPACE}:`)).path

// Runs `interaction` on the mounted harness `h`: prepared and finished unmeasured, with
// pending timers run out on each side. Resolves to `{ name, commits, components, renderMs }`.
export async function runInteraction(h, interaction) {
  if (interaction.prepare) await act(async () => interaction.prepare(h))
  await h.idle()
  const result = await h.measure(() => interaction.run(h))
  if (interaction.after) await act(async () => interaction.after(h))
  await h.idle()
  return { name: interaction.name, ...result }
}

// Runs every interaction once, in order, on a fresh App over `items`.
export async function measureInteractions(items) {
  const h = await mountApp(items)
  const results = []
  try {
    for (const interaction of INTERACTIONS) results.push(await runInteraction(h, interaction))
  } finally {
    await h.unmount()
  }
  return results
}
