import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  AGENT_ACCESS,
  DateTimeField,
  STATUSES,
  StatusChip,
  TagEditor,
  tagsOf,
} from '../editor/components/PropertyBar.jsx'
import { PropertyMenu } from '../editor/components/PropertyMenu.jsx'
import { isComposing } from '../ui/keys.js'
import { cellKind, cellText, sortRows, tableColumns, typedValue } from './folderRows.js'

// Rows are one fixed height, taller for touch, so only those in sight (plus a margin) are
// drawn: a folder of thousands scrolls as lightly as a short one.
const ROW_HEIGHT = 40
const TOUCH_ROW_HEIGHT = 48
const OVERSCAN = 10
// Drawn before the table is measured (and in tests, which have no layout).
const UNMEASURED_HEIGHT = 800

const rowHeight = () =>
  globalThis.matchMedia?.('(pointer: coarse)').matches ? TOUCH_ROW_HEIGHT : ROW_HEIGHT

// The pages inside a page as a table (docs/03 §4 item 3): the title, then a column per
// frontmatter key the pages have. Headers sort; cells edit through `onEdit`. It scrolls both
// ways in its own box, so a phone pans across the columns.
// - `notes`: as `folderView` lists them, with edits under way already applied.
// - `onOpen(note)`: opens a page; `onEdit(note, key, value)`: writes a property (`null`
//   removes it).
export function FolderTable({ notes, readOnly, onOpen, onEdit }) {
  const columns = useMemo(() => tableColumns(notes), [notes])
  const [sort, setSort] = useState({ key: 'title', dir: 1 })
  const rows = useMemo(() => sortRows(notes, sort), [notes, sort])
  const headerId = useId()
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
  const sortBy = (key) =>
    setSort((current) => ({ key, dir: current.key === key ? -current.dir : 1 }))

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
            <HeaderCell
              id={`${headerId}-title`}
              label="Title"
              sortKey="title"
              sort={sort}
              onSort={sortBy}
            />
            {columns.map((column, at) => (
              <HeaderCell
                key={column.key}
                id={`${headerId}-${at}`}
                label={column.label}
                sortKey={column.key}
                sort={sort}
                onSort={sortBy}
              />
            ))}
          </tr>
        </thead>
        <tbody>
          {first > 0 && <tr aria-hidden="true" style={{ height: first * height }} />}
          {rows.slice(first, last).map((note, index) => (
            <Row
              key={note.path}
              note={note}
              index={first + index}
              height={height}
              columns={columns}
              headerId={headerId}
              readOnly={readOnly}
              onOpen={onOpen}
              onEdit={onEdit}
            />
          ))}
          {last < rows.length && (
            <tr aria-hidden="true" style={{ height: (rows.length - last) * height }} />
          )}
        </tbody>
      </table>
    </div>
  )
}

function HeaderCell({ id, label, sortKey, sort, onSort }) {
  const sorted = sort.key === sortKey
  return (
    <th
      scope="col"
      aria-sort={sorted ? (sort.dir > 0 ? 'ascending' : 'descending') : 'none'}
      className={`${cellBox} border-b border-stone-200 font-medium text-stone-500 dark:border-stone-700 dark:text-stone-400 ${sortKey === 'title' ? 'min-w-56' : ''}`}
    >
      <button
        type="button"
        onClick={() => onSort(sortKey)}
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

function Row({ note, index, height, columns, headerId, readOnly, onOpen, onEdit }) {
  const titleId = useId()
  return (
    <tr aria-rowindex={index + 2} style={{ height }}>
      <th
        scope="row"
        className={`${cellBox} border-b border-stone-100 font-normal dark:border-stone-800`}
      >
        <button
          type="button"
          onClick={() => onOpen(note)}
          className="flex w-full min-w-0 items-center gap-1.5 rounded-md px-2 py-1 text-left font-medium transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
        >
          {note.icon && <span aria-hidden="true">{note.icon}</span>}
          <span id={titleId} className="truncate">
            {note.title}
          </span>
        </button>
      </th>
      {columns.map((column, at) => (
        <td
          key={column.key}
          className={`${cellBox} min-w-40 border-b border-stone-100 dark:border-stone-800`}
        >
          <Cell
            note={note}
            column={column}
            // Header ids go by column number: keys may hold spaces.
            labelledBy={`${headerId}-${at} ${titleId}`}
            readOnly={readOnly}
            onEdit={onEdit}
          />
        </td>
      ))}
    </tr>
  )
}

// One property of one page, edited as the property bar edits it.
function Cell({ note, column, labelledBy, readOnly, onEdit }) {
  const { key, label } = column
  const value = note.properties?.[key]
  const kind = cellKind(key, value)
  const fieldId = useId()
  const change = (next) => onEdit(note, key, next)
  const spokenLabel = `${label} of ${note.title}`
  if (kind === 'status' || kind === 'access') {
    return (
      <PropertyMenu
        labelledBy={labelledBy}
        value={cellText(value)}
        options={kind === 'status' ? STATUSES : AGENT_ACCESS}
        renderValue={(option) =>
          kind === 'status' ? <StatusChip option={option} /> : <span>{option.label}</span>
        }
        onChange={(next) => change(next || null)}
        readOnly={readOnly}
      />
    )
  }
  if (kind === 'tags') {
    const tags = tagsOf(note.properties)
    if (readOnly) return <span className="block truncate px-2">{tags.join(', ')}</span>
    return (
      // One line, scrolling sideways, so the row keeps its height.
      <div className="overflow-x-auto [&>div]:flex-nowrap">
        <label htmlFor={fieldId} className="sr-only">
          {spokenLabel}
        </label>
        <TagEditor
          id={fieldId}
          tags={tags}
          onChange={(next) => change(next.length ? next : null)}
        />
      </div>
    )
  }
  if (kind === 'date' || kind === 'time') {
    return (
      <>
        <label htmlFor={fieldId} className="sr-only">
          {spokenLabel}
        </label>
        <DateTimeField
          id={fieldId}
          type={kind}
          value={cellText(value)}
          onChange={(next) => change(next || null)}
          readOnly={readOnly}
        />
      </>
    )
  }
  if (kind === 'check') {
    return (
      <input
        type="checkbox"
        checked={value}
        disabled={readOnly}
        aria-labelledby={labelledBy}
        onChange={(event) => change(event.target.checked)}
        className="mx-2 size-4 accent-indigo-600"
      />
    )
  }
  if (kind === 'list' || readOnly) {
    return (
      <span className="block truncate px-2" title={cellText(value)}>
        {cellText(value)}
      </span>
    )
  }
  return <TextCell value={value} label={spokenLabel} onCommit={change} />
}

// A line of text written when left or on Enter; Escape puts the value back.
function TextCell({ value, label, onCommit }) {
  const shown = cellText(value)
  const [draft, setDraft] = useState(null)
  const commit = () => {
    if (draft === null) return
    setDraft(null)
    if (draft !== shown) onCommit(typedValue(draft, value))
  }
  return (
    <input
      value={draft ?? shown}
      aria-label={label}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        if (isComposing(event)) return
        if (event.key === 'Enter') {
          event.preventDefault()
          commit()
        } else if (event.key === 'Escape' && draft !== null) {
          event.preventDefault()
          setDraft(null)
        }
      }}
      placeholder="Empty"
      className="min-h-7 w-full rounded-md bg-transparent px-2 py-1 outline-none transition-colors duration-[120ms] placeholder:text-stone-400 hover:bg-stone-100 focus-visible:bg-stone-100 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:placeholder:text-stone-500 dark:hover:bg-stone-800 dark:focus-visible:bg-stone-800 dark:focus-visible:ring-indigo-900"
    />
  )
}

const cellBox = 'max-w-80 overflow-hidden px-1 align-middle whitespace-nowrap'
