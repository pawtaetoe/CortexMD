import { Fragment, useLayoutEffect, useRef, useState } from 'react'

// Rows are one fixed height, taller for touch, so only those in sight (plus a margin) are
// drawn: thousands scroll as lightly as a few.
const ROW_HEIGHT = 40
const TOUCH_ROW_HEIGHT = 48
const OVERSCAN = 10
// Drawn before the table is measured (and in tests, which have no layout).
const UNMEASURED_HEIGHT = 800

const rowHeight = () =>
  globalThis.matchMedia?.('(pointer: coarse)').matches ? TOUCH_ROW_HEIGHT : ROW_HEIGHT

export const cellBox = 'max-w-80 overflow-hidden px-1 align-middle whitespace-nowrap'

// A table drawing only the rows in sight, with sorting headers (docs/03 §4 item 3). It
// scrolls both ways in its own box, so a phone pans across the columns.
// - `headers`: `[{ key, id, label, wide }]`, `id` naming the header for its cells, `wide`
//   for the first, naming column.
// - `sort` (`{ key, dir }`), `onSort(key)`: the order shown, and a header pressed.
// - `renderRow(row, { index, height })`: the `<tr>` of one row, `aria-rowindex` index + 2.
export function VirtualTable({ rows, rowKey, headers, sort, onSort, renderRow }) {
  const scroller = useRef(null)
  const [frame, setFrame] = useState({ top: 0, height: 0 })
  const measure = () => {
    const box = scroller.current
    if (box) setFrame({ top: box.scrollTop, height: box.clientHeight })
  }
  useLayoutEffect(() => {
    measure()
    if (typeof ResizeObserver !== 'function') return undefined
    const observer = new ResizeObserver(measure)
    observer.observe(scroller.current)
    return () => observer.disconnect()
  }, [])

  const height = rowHeight()
  const first = Math.max(0, Math.floor(frame.top / height) - OVERSCAN)
  const count = Math.ceil((frame.height || UNMEASURED_HEIGHT) / height) + 2 * OVERSCAN
  const last = Math.min(rows.length, first + count)

  return (
    <div
      ref={scroller}
      onScroll={measure}
      className="min-h-0 flex-1 overflow-auto overscroll-contain px-6 pb-6"
    >
      <table
        aria-rowcount={rows.length + 1}
        className="min-w-full border-separate border-spacing-0 text-left text-sm"
      >
        <thead className="sticky top-0 z-[1] bg-white dark:bg-stone-950">
          <tr aria-rowindex={1}>
            {headers.map((header) => (
              <HeaderCell key={header.key} header={header} sort={sort} onSort={onSort} />
            ))}
          </tr>
        </thead>
        <tbody>
          {first > 0 && <tr aria-hidden="true" style={{ height: first * height }} />}
          {rows.slice(first, last).map((row, index) => (
            <Fragment key={rowKey(row)}>
              {renderRow(row, { index: first + index, height })}
            </Fragment>
          ))}
          {last < rows.length && (
            <tr aria-hidden="true" style={{ height: (rows.length - last) * height }} />
          )}
        </tbody>
      </table>
    </div>
  )
}

function HeaderCell({ header, sort, onSort }) {
  const { key, id, label, wide } = header
  const sorted = sort.key === key
  return (
    <th
      scope="col"
      aria-sort={sorted ? (sort.dir > 0 ? 'ascending' : 'descending') : 'none'}
      className={`${cellBox} border-b border-stone-200 font-medium text-stone-500 dark:border-stone-700 dark:text-stone-400 ${wide ? 'min-w-56' : ''}`}
    >
      <button
        type="button"
        onClick={() => onSort(key)}
        className="flex w-full items-center gap-1 rounded-md px-2 py-1 text-left transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
      >
        <span id={id} className="truncate">
          {label}
        </span>
        <span aria-hidden="true" className="w-3 shrink-0 text-xs">
          {sorted ? (sort.dir > 0 ? '▲' : '▼') : ''}
        </span>
      </button>
    </th>
  )
}
