import { memo, useCallback, useMemo, useState } from 'react'
import { ancestorKeys, ancestorPages, childPages } from '../pages/noteTree.js'
import { BlockMenu } from '../editor/components/BlockMenu.jsx'
import { sideOf } from '../vault/sides.js'

// Crumbs shown in full; a longer trail keeps the first and the last two.
const MAX_CRUMBS = 4

// Pages a menu lists before it gets a search box.
const SEARCH_FROM = 8

// The ellipsis's key and menu id; no note key starts with '/'.
const FOLDED = '/folded'

const crumbHover =
  'rounded-md transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800 dark:hover:text-stone-100'
const crumbButton = `px-1 py-0.5 ${crumbHover}`
const openButton = 'bg-stone-100 text-stone-800 dark:bg-stone-800 dark:text-stone-100'

// The open page's trail of holding pages in the page bar, each opening its page; the page
// itself comes last. A chevron after each crumb lists the pages beside it, if any. Shows nothing for
// a top-level page; the files never change for it.
// - `path`, `title`: the open page.
// - `titles`: every note's path to its title.
// - `onOpen(entry, focus)`: opens a page, the cursor in its text.
export const Breadcrumbs = memo(function Breadcrumbs({ path, title, titles, onOpen }) {
  // The open menu (`{ id, anchor, opener, label, pages, checked? }`), or null.
  const [menu, setMenu] = useState(null)
  const closeMenu = useCallback(
    (returnFocus) => {
      setMenu(null)
      if (returnFocus) menu?.opener.focus()
    },
    [menu],
  )
  const trail = useMemo(() => crumbTrail(path, title, titles), [path, title, titles])
  if (!trail.length) return null
  const full = trail.map((crumb) => crumb.title).join(' / ')
  // Middle crumbs fold into one ellipsis that lists them.
  const folded = trail.length > MAX_CRUMBS ? trail.slice(1, -2) : []
  const shown = folded.length ? [trail[0], { folded }, ...trail.slice(-2)] : trail
  const open = (page) => onOpen({ path: page.path, title: page.title }, 'body')

  const toggleMenu = (button, contents) => {
    if (menu) return setMenu(null)
    const rect = button.getBoundingClientRect()
    const anchor = { left: rect.left, top: rect.top, bottom: rect.bottom }
    setMenu({ ...contents, opener: button, anchor })
  }

  const choose = (id) => {
    const page = menu.pages[Number(id)]
    // The open page is already open; focus goes back to the chevron.
    if (page.path === path) return closeMenu(true)
    setMenu(null)
    open(page)
  }

  return (
    <>
      <nav aria-label="Breadcrumb" title={full} className="min-w-0">
        <ol className="flex min-w-0 items-center text-sm text-stone-500 dark:text-stone-400">
          {shown.map((crumb, index) => (
            <li key={crumb.key ?? FOLDED} className="flex min-w-0 items-center">
              {index > 0 && (
                <span
                  aria-hidden="true"
                  className="shrink-0 px-1 text-stone-400 dark:text-stone-500"
                >
                  /
                </span>
              )}
              <Crumb
                crumb={crumb}
                menuOpen={menu?.id === FOLDED}
                onOpen={open}
                onFolded={(button) =>
                  toggleMenu(button, { id: FOLDED, label: 'Folded pages', pages: folded })
                }
              />
              {crumb.beside?.pages.length > 0 && (
                <BesideButton
                  label={`Show pages ${crumb.path ? 'next to' : 'in'} ${crumb.title}`}
                  open={menu?.id === crumb.key}
                  onClick={(button) => toggleMenu(button, { id: crumb.key, ...crumb.beside })}
                />
              )}
            </li>
          ))}
        </ol>
      </nav>
      {menu && (
        <BlockMenu
          label={menu.label}
          groups={[
            {
              items: menu.pages.map((page, index) => ({
                id: String(index),
                label: page.title,
                checked: menu.checked === undefined ? undefined : page.path === menu.checked,
                // A folder with no page of its own has nothing to open.
                disabled: !page.path,
              })),
            },
          ]}
          anchor={menu.anchor}
          opener={menu.opener}
          onRun={choose}
          onClose={closeMenu}
          searchable={menu.pages.length > SEARCH_FROM}
          noun="pages"
        />
      )}
    </>
  )
})

// The crumbs for `path`, none for a top-level page, each with the menu its chevron opens
// (`beside`): the pages next to it, its own checked; a folder with no page lists the pages
// in it, the trail's page checked.
function crumbTrail(path, title, titles) {
  const ancestors = ancestorPages(path, titles)
  if (!ancestors.length) return []
  const keys = ancestorKeys(path)
  // Pages next to a top-level page are those on its own side.
  const side = sideOf(path)
  const own = new Map([...titles].filter(([page]) => sideOf(page) === side))
  const trail = [
    ...ancestors.map((page, index) => ({ ...page, key: keys[index] })),
    { path, title, key: path.replace(/\.md$/, ''), current: true },
  ]
  return trail.map((crumb, index) => ({
    ...crumb,
    beside: crumb.path
      ? {
          label: `Pages next to ${crumb.title}`,
          pages: childPages(index ? trail[index - 1].key : '', own),
          checked: crumb.path,
        }
      : {
          label: `Pages in ${crumb.title}`,
          pages: childPages(crumb.key, own),
          checked: trail[index + 1].path,
        },
  }))
}

function Crumb({ crumb, menuOpen, onOpen, onFolded }) {
  if (crumb.folded) {
    const names = crumb.folded.map((page) => page.title).join(' / ')
    return (
      <button
        type="button"
        aria-label={`Show ${names}`}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onClick={(event) => onFolded(event.currentTarget)}
        className={`shrink-0 ${crumbButton} ${menuOpen ? openButton : ''}`}
      >
        <span aria-hidden="true">…</span>
      </button>
    )
  }
  if (crumb.current) {
    return (
      <span aria-current="page" className="truncate px-1 text-stone-800 dark:text-stone-100">
        {crumb.title}
      </span>
    )
  }
  // A folder with no page of its own has nothing to open.
  if (!crumb.path) return <span className="truncate px-1">{crumb.title}</span>
  return (
    <button
      type="button"
      onClick={() => onOpen(crumb)}
      className={`max-w-48 truncate ${crumbButton}`}
    >
      {crumb.title}
    </button>
  )
}

// A fixed-width chevron after a crumb, so the trail never shifts.
function BesideButton({ label, open, onClick }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-haspopup="menu"
      aria-expanded={open}
      onClick={(event) => onClick(event.currentTarget)}
      className={`flex size-5 shrink-0 items-center justify-center ${crumbHover} ${open ? openButton : 'text-stone-400 dark:text-stone-500'}`}
    >
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        className="size-3.5 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
      >
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>
  )
}
