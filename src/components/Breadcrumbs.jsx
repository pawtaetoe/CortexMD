import { useCallback, useState } from 'react'
import { ancestorPages } from '../noteTree.js'
import { BlockMenu } from './BlockMenu.jsx'

// Crumbs shown in full; a longer trail keeps the first and the last two.
const MAX_CRUMBS = 4

const crumbButton =
  'rounded-md px-1 py-0.5 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800 dark:hover:text-stone-100'

// The open page's trail of holding pages in the page bar, each opening its page; the page
// itself comes last. Shows nothing for a top-level page; the files never change for it.
// - `path`, `title`: the open page.
// - `titles`: every note's path to its title.
// - `onOpen(entry, focus)`: opens a holding page, the cursor in its text.
export function Breadcrumbs({ path, title, titles, onOpen }) {
  // The folded pages' menu (`{ anchor, opener }`), or null.
  const [menu, setMenu] = useState(null)
  const closeMenu = useCallback(
    (returnFocus) => {
      setMenu(null)
      if (returnFocus) menu?.opener.focus()
    },
    [menu],
  )
  const ancestors = ancestorPages(path, titles)
  if (!ancestors.length) return null
  const trail = [...ancestors, { path, title, current: true }]
  const full = trail.map((crumb) => crumb.title).join(' / ')
  // Middle crumbs fold into one ellipsis that lists them.
  const folded = trail.length > MAX_CRUMBS ? trail.slice(1, -2) : []
  const shown = folded.length ? [trail[0], { folded }, ...trail.slice(-2)] : trail
  const open = (page) => onOpen({ path: page.path, title: page.title }, 'body')

  const toggleMenu = (button) => {
    if (menu) return setMenu(null)
    const rect = button.getBoundingClientRect()
    setMenu({ opener: button, anchor: { left: rect.left, top: rect.top, bottom: rect.bottom } })
  }

  return (
    <>
      <nav aria-label="Breadcrumb" title={full} className="min-w-0 flex-1">
        <ol className="flex min-w-0 items-center text-sm text-stone-500 dark:text-stone-400">
          {shown.map((crumb, index) => (
            <li key={crumb.path ?? `crumb-${index}`} className="flex min-w-0 items-center">
              {index > 0 && (
                <span
                  aria-hidden="true"
                  className="shrink-0 px-1 text-stone-400 dark:text-stone-500"
                >
                  /
                </span>
              )}
              <Crumb crumb={crumb} menuOpen={Boolean(menu)} onOpen={open} onFolded={toggleMenu} />
            </li>
          ))}
        </ol>
      </nav>
      {menu && (
        <BlockMenu
          label="Folded pages"
          groups={[
            {
              items: folded.map((page, index) => ({
                id: String(index),
                label: page.title,
                // A folder with no page of its own has nothing to open.
                disabled: !page.path,
              })),
            },
          ]}
          anchor={menu.anchor}
          opener={menu.opener}
          onRun={(id) => {
            setMenu(null)
            open(folded[Number(id)])
          }}
          onClose={closeMenu}
        />
      )}
    </>
  )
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
        className={`shrink-0 ${crumbButton} ${menuOpen ? 'bg-stone-100 text-stone-800 dark:bg-stone-800 dark:text-stone-100' : ''}`}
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
