// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Breadcrumbs } from '../Breadcrumbs.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const titles = new Map([
  ['a.md', 'Area'],
  ['zen.md', 'Zen'],
  ['a/b.md', 'Books'],
  ['a/music.md', 'Music'],
  ['a/b/c.md', 'Classics'],
  ['a/b/poems.md', 'Poems'],
  ['a/b/anthology.md', 'Anthology'],
  ['a/b/drafts/idea.md', 'Idea'],
  ['a/b/c/d.md', 'Dumas'],
  ['meetings/standup.md', 'Standup'],
  ['meetings/retro.md', 'Retro'],
])

let root, container, onOpen

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onOpen = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

function mount(path, title, notes = titles) {
  act(() => root.render(createElement(Breadcrumbs, { path, title, titles: notes, onOpen })))
}

const items = () => [...container.querySelectorAll('li')].map((item) => item.textContent)
const isChevron = (button) => button.getAttribute('aria-label')?.startsWith('Show pages')
// The crumbs and the ellipsis, without the chevrons.
const buttons = () => [...container.querySelectorAll('button')].filter((b) => !isChevron(b))
const chevrons = () => [...container.querySelectorAll('button')].filter(isChevron)
const menu = () => container.querySelector('[role="menu"]')
const entries = () => [...menu().querySelectorAll('[role^="menuitem"]')]
const escape = () =>
  act(() => {
    menu().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
  })

describe('Breadcrumbs', () => {
  it('shows nothing for a top-level page', () => {
    mount('a.md', 'Area')
    expect(container.innerHTML).toBe('')
  })

  it('trails the holding pages, then the page itself, not a link', () => {
    mount('a/b/c.md', 'Classics')
    expect(container.querySelector('nav').getAttribute('aria-label')).toBe('Breadcrumb')
    expect(items()).toEqual(['Area', '/Books', '/Classics'])
    expect(buttons().map((button) => button.textContent)).toEqual(['Area', 'Books'])
    expect(container.querySelector('[aria-current="page"]').textContent).toBe('Classics')
  })

  it('opens a holding page on click, the cursor in its text', () => {
    mount('a/b/c.md', 'Classics')
    act(() => buttons()[1].click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'a/b.md', title: 'Books' }, 'body')
  })

  it('shows four crumbs in full', () => {
    mount('a/b/c/d.md', 'Dumas')
    expect(items()).toEqual(['Area', '/Books', '/Classics', '/Dumas'])
  })

  it('folds the middle of a longer trail into an ellipsis naming it', () => {
    mount('a/b/c/d/e.md', 'Essays')
    expect(container.querySelector('nav').title).toBe('Area / Books / Classics / Dumas / Essays')
    expect(buttons().map((button) => button.textContent)).toEqual(['Area', '…', 'Dumas'])
    const ellipsis = buttons()[1]
    expect(ellipsis.getAttribute('aria-label')).toBe('Show Books / Classics')
    expect(ellipsis.getAttribute('aria-expanded')).toBe('false')
    expect(container.querySelector('[aria-current="page"]').textContent).toBe('Essays')
  })

  it('lists the folded pages in a menu, each opening its page', () => {
    mount('a/b/c/d/e.md', 'Essays')
    act(() => buttons()[1].click())
    expect(buttons()[1].getAttribute('aria-expanded')).toBe('true')
    expect(menu().getAttribute('aria-label')).toBe('Folded pages')
    expect(entries().map((entry) => entry.textContent)).toEqual(['Books', 'Classics'])
    expect(entries().every((entry) => entry.getAttribute('role') === 'menuitem')).toBe(true)
    expect(document.activeElement).toBe(entries()[0])
    act(() => entries()[1].click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'a/b/c.md', title: 'Classics' }, 'body')
    expect(menu()).toBeNull()
  })

  it('closes the folded pages’ menu on Esc, focus back on the ellipsis', () => {
    mount('a/b/c/d/e.md', 'Essays')
    act(() => buttons()[1].click())
    escape()
    expect(menu()).toBeNull()
    expect(document.activeElement).toBe(buttons()[1])
  })

  it('names a folder with no page of its own, with nothing to open', () => {
    mount('meetings/standup.md', 'Standup')
    expect(items()).toEqual(['meetings', '/Standup'])
    expect(buttons()).toEqual([])
  })

  it('puts a chevron after every crumb but the ellipsis', () => {
    mount('a/b/c/d/e.md', 'Essays', new Map([...titles, ['a/b/c/d/e.md', 'Essays']]))
    expect(chevrons().map((chevron) => chevron.getAttribute('aria-label'))).toEqual([
      'Show pages next to Area',
      'Show pages next to Dumas',
      'Show pages next to Essays',
    ])
    expect(chevrons().every((chevron) => chevron.getAttribute('aria-haspopup') === 'menu')).toBe(
      true,
    )
  })

  it('lists a holding page and its siblings in sidebar order, the page checked', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[1].click())
    expect(chevrons()[1].getAttribute('aria-expanded')).toBe('true')
    expect(menu().getAttribute('aria-label')).toBe('Pages next to Books')
    expect(entries().map((entry) => entry.textContent)).toEqual(['✓Books', 'Music'])
    expect(entries().map((entry) => entry.getAttribute('aria-checked'))).toEqual(['true', 'false'])
  })

  it('lists the top-level pages beside the first crumb', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[0].click())
    expect(entries().map((entry) => entry.textContent)).toEqual(['✓Area', 'Zen'])
  })

  it('opens a sibling with the cursor in its text, closing the menu', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[1].click())
    act(() => entries()[1].click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'a/music.md', title: 'Music' }, 'body')
    expect(menu()).toBeNull()
  })

  it('lists the open page’s siblings, leaving out folders with no page', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[2].click())
    expect(menu().getAttribute('aria-label')).toBe('Pages next to Classics')
    expect(entries().map((entry) => entry.textContent)).toEqual(['Anthology', '✓Classics', 'Poems'])
  })

  it('choosing the open page closes the menu, focus back on its chevron', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[2].click())
    act(() => entries()[1].click())
    expect(onOpen).not.toHaveBeenCalled()
    expect(menu()).toBeNull()
    expect(document.activeElement).toBe(chevrons()[2])
  })

  it('lists the pages in a folder with no page of its own, the trail’s page checked', () => {
    mount('meetings/standup.md', 'Standup')
    const folder = chevrons()[0]
    expect(folder.getAttribute('aria-label')).toBe('Show pages in meetings')
    act(() => folder.click())
    expect(menu().getAttribute('aria-label')).toBe('Pages in meetings')
    expect(entries().map((entry) => entry.textContent)).toEqual(['Retro', '✓Standup'])
    act(() => entries()[0].click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'meetings/retro.md', title: 'Retro' }, 'body')
  })

  it('puts no chevron after a folder holding only folders', () => {
    mount('meetings/2024/standup.md', 'Standup', new Map([['meetings/2024/standup.md', 'Standup']]))
    expect(items()).toEqual(['meetings', '/2024', '/Standup'])
    expect(chevrons().map((chevron) => chevron.getAttribute('aria-label'))).toEqual([
      'Show pages in 2024',
      'Show pages next to Standup',
    ])
  })

  it('puts no chevron after an open page missing from the list with no siblings', () => {
    mount('zen/new.md', 'New')
    expect(chevrons().map((chevron) => chevron.getAttribute('aria-label'))).toEqual([
      'Show pages next to Zen',
    ])
  })

  it('keeps the ellipsis apart from a first crumb named folded', () => {
    const notes = new Map([
      ['folded.md', 'Folded'],
      ['folded/b.md', 'B'],
      ['folded/b/c.md', 'C'],
      ['folded/b/c/d.md', 'D'],
    ])
    mount('folded/b/c/d/e.md', 'E', notes)
    act(() => buttons()[1].click())
    expect(buttons()[1].getAttribute('aria-expanded')).toBe('true')
    expect(chevrons()[0].getAttribute('aria-expanded')).toBe('false')
  })

  it('closes a chevron’s menu on Esc, focus back on the chevron', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[0].click())
    escape()
    expect(menu()).toBeNull()
    expect(document.activeElement).toBe(chevrons()[0])
    expect(chevrons()[0].getAttribute('aria-expanded')).toBe('false')
  })

  it('closes the menu on a second click of its chevron', () => {
    mount('a/b/c.md', 'Classics')
    act(() => chevrons()[0].click())
    act(() => chevrons()[0].click())
    expect(menu()).toBeNull()
  })

  describe('with many siblings', () => {
    const many = (count) =>
      new Map([
        ['box.md', 'Box'],
        ...Array.from({ length: count }, (_, index) => [`box/p${index}.md`, `Page ${index}`]),
      ])

    it('lists eight without a search box', () => {
      mount('box/p0.md', 'Page 0', many(8))
      act(() => chevrons()[1].click())
      expect(container.querySelector('input[type="search"]')).toBeNull()
      expect(entries()).toHaveLength(8)
    })

    it('searches nine by title', () => {
      mount('box/p0.md', 'Page 0', many(9))
      act(() => chevrons()[1].click())
      const search = container.querySelector('input[type="search"]')
      expect(search.placeholder).toBe('Search pages')
      expect(document.activeElement).toBe(search)
      const options = () => [...container.querySelectorAll('[role="option"]')]
      expect(options()).toHaveLength(9)
      expect(options().map((option) => option.getAttribute('aria-current'))).toEqual([
        'true',
        ...Array(8).fill(null),
      ])
      const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
      act(() => {
        setValue.call(search, 'page 8')
        search.dispatchEvent(new Event('input', { bubbles: true }))
      })
      expect(options().map((option) => option.textContent)).toEqual(['Page 8'])
      act(() => {
        search.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
      })
      expect(onOpen).toHaveBeenCalledWith({ path: 'box/p8.md', title: 'Page 8' }, 'body')
    })
  })
})
