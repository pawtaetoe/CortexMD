import { memo } from 'react'
import { PageLink } from './PageLink.jsx'

// The shared page and the pages inside it, as the app's sidebar shows a page tree:
// expanding and collapsing is instant, only the caret turns (docs/03 §4).
// - `current`: the open page's path; `onOpen(path)` opens another.
// - `folds`: the reader's chosen folds, path to open; `onFold(path, open)` adds one.
//   The rest follow the open page: its parents show open.
export const TreeNav = memo(function TreeNav({ tree, current, folds, onFold, onOpen }) {
  const parents = new Set([tree.rootPath, ...tree.ancestors(current)])
  const isOpen = (path) => folds.get(path) ?? parents.has(path)
  const toggle = (path) => onFold(path, !isOpen(path))

  return (
    <nav aria-label="Pages">
      <ul className="space-y-0.5">
        <TreeRow
          page={{ path: tree.rootPath, title: tree.titles.get(tree.rootPath) }}
          tree={tree}
          depth={0}
          current={current}
          isOpen={isOpen}
          onToggle={toggle}
          onOpen={onOpen}
        />
      </ul>
    </nav>
  )
})

function TreeRow({ page, tree, depth, current, isOpen, onToggle, onOpen }) {
  const children = tree.childrenOf(page.path)
  const open = children.length > 0 && isOpen(page.path)
  const here = page.path === current
  const icon = tree.icons.get(page.path)
  return (
    <li>
      <div
        className={`flex min-h-11 items-center rounded-lg pr-2 transition-colors duration-[120ms] md:min-h-9 ${
          here
            ? 'bg-stone-200/70 text-stone-950 dark:bg-stone-800 dark:text-stone-50'
            : 'text-stone-700 hover:bg-stone-100 dark:text-stone-300 dark:hover:bg-stone-800/60'
        }`}
        style={{ paddingLeft: `${depth * 0.875 + 0.25}rem` }}
      >
        {children.length > 0 ? (
          <button
            type="button"
            onClick={() => onToggle(page.path)}
            aria-expanded={open}
            aria-label={`${open ? 'Collapse' : 'Expand'} ${page.title}`}
            className="flex size-8 shrink-0 items-center justify-center rounded-md text-stone-500 hover:bg-stone-200 focus-visible:outline-2 focus-visible:outline-indigo-500 dark:text-stone-400 dark:hover:bg-stone-700"
          >
            <span aria-hidden="true" className={`inline-block text-sm ${open ? 'rotate-90' : ''}`}>
              ▸
            </span>
          </button>
        ) : (
          <span className="size-8 shrink-0" aria-hidden="true" />
        )}
        <PageLink
          path={page.path}
          onOpen={onOpen}
          aria-current={here ? 'page' : undefined}
          // Full title on hover; it equals the name, so it's read once.
          title={page.title}
          className={`min-w-0 flex-1 truncate rounded-md px-1 text-[0.9375rem] leading-9 focus-visible:outline-2 focus-visible:outline-indigo-500 ${here ? 'font-medium' : ''}`}
        >
          {icon && (
            <span aria-hidden="true" className="mr-1.5">
              {icon}
            </span>
          )}
          {page.title}
        </PageLink>
      </div>
      {open && (
        <ul className="space-y-0.5">
          {children.map((child) => (
            <TreeRow
              key={child.path}
              page={child}
              tree={tree}
              depth={depth + 1}
              current={current}
              isOpen={isOpen}
              onToggle={onToggle}
              onOpen={onOpen}
            />
          ))}
        </ul>
      )}
    </li>
  )
}
