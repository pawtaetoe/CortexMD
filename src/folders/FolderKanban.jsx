import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { STATUSES, StatusChip } from '../editor/components/PropertyBar.jsx'
import { PropertyMenu } from '../editor/components/PropertyMenu.jsx'
import { FlipGroup } from '../ui/FlipGroup.jsx'
import { boardColumns, neighbourStatus, statusOf } from './folderRows.js'

const CARD_DRAG = 'application/x-cortexmd-card'
const NO_MOVES = []

// The pages inside a page as a board by `status` (docs/03 §4 item 3), each column named in
// words, never by colour alone. A card moves to another column by dragging it, by Alt+←/→
// on it, or by its Status menu (the way on a touch screen, where nothing drags). Cards
// slide to their new places (FLIP). On a phone the columns are a sideways swipe, one at a
// time.
// - `onMove(note, status)`: sets the page's status ('' removes it).
export function FolderKanban({ notes, readOnly, onOpen, onMove }) {
  const columns = useMemo(() => boardColumns(notes), [notes])
  const [dragging, setDragging] = useState(null)
  const [target, setTarget] = useState(null)
  const board = useRef(null)
  // A card moved from the keyboard or its menu keeps focus, in its new column.
  const follow = useRef(null)
  useEffect(() => {
    const path = follow.current
    if (!path) return
    const card = board.current?.querySelector(`[data-card="${CSS.escape(path)}"]`)
    if (!card) return
    follow.current = null
    card.focus()
  }, [columns])

  const move = (note, status, keepFocus = false) => {
    if (status === null || status === statusOf(note)) return
    if (keepFocus) follow.current = note.path
    onMove(note, status)
  }
  const endDrag = () => {
    setDragging(null)
    setTarget(null)
  }

  return (
    <div ref={board} className="flex min-h-0 flex-1 flex-col">
      <FlipGroup
        watch={[columns]}
        moves={NO_MOVES}
        settled
        className="flex min-h-0 flex-1 snap-x snap-mandatory gap-3 overflow-x-auto overscroll-x-contain px-6 pb-6 md:snap-none"
      >
        {columns.map((column) => (
          <Column
            key={column.value || 'none'}
            column={column}
            columns={columns}
            readOnly={readOnly}
            dropping={Boolean(dragging)}
            targeted={target === column.value}
            onOver={() => setTarget(column.value)}
            onDrop={() => {
              if (dragging) move(dragging, column.value)
              endDrag()
            }}
            onOpen={onOpen}
            onMove={move}
            onDragStart={setDragging}
            onDragEnd={endDrag}
            draggingPath={dragging?.path}
          />
        ))}
      </FlipGroup>
    </div>
  )
}

function Column({
  column,
  columns,
  readOnly,
  dropping,
  targeted,
  onOver,
  onDrop,
  onOpen,
  onMove,
  onDragStart,
  onDragEnd,
  draggingPath,
}) {
  const headingId = useId()
  const drop =
    dropping && !readOnly
      ? {
          onDragOver: (event) => {
            event.preventDefault()
            event.dataTransfer.dropEffect = 'move'
            onOver()
          },
          onDrop: (event) => {
            event.preventDefault()
            onDrop()
          },
        }
      : {}
  return (
    <section
      aria-labelledby={headingId}
      {...drop}
      className={`flex w-72 shrink-0 snap-start flex-col rounded-xl bg-stone-50 transition-colors duration-[120ms] max-md:w-[85%] dark:bg-stone-900 ${
        targeted
          ? 'bg-indigo-50 ring-1 ring-indigo-300 ring-inset dark:bg-indigo-950/60 dark:ring-indigo-700'
          : ''
      }`}
    >
      <h2 id={headingId} className="flex items-center gap-2 px-3 pt-3 pb-2 text-sm font-medium">
        {column.value ? (
          <StatusChip option={column} />
        ) : (
          <span className="text-stone-600 dark:text-stone-300">{column.label}</span>
        )}
        <span className="text-stone-500 dark:text-stone-400">
          {column.notes.length}
          <span className="sr-only"> {column.notes.length === 1 ? 'page' : 'pages'}</span>
        </span>
      </h2>
      <ul className="flex min-h-16 flex-col gap-2 overflow-y-auto px-2 pb-2">
        {column.notes.map((note) => (
          <Card
            key={note.path}
            note={note}
            columns={columns}
            readOnly={readOnly}
            dragged={draggingPath === note.path}
            onOpen={onOpen}
            onMove={onMove}
            onDragStart={onDragStart}
            onDragEnd={onDragEnd}
          />
        ))}
      </ul>
    </section>
  )
}

function Card({ note, columns, readOnly, dragged, onOpen, onMove, onDragStart, onDragEnd }) {
  const titleId = useId()
  const statusId = useId()
  const status = statusOf(note)
  return (
    <li data-flip={note.path}>
      {/* The wrapper lifts: WebKit does not reliably drag a button. */}
      <div
        draggable={!readOnly}
        onDragStart={(event) => {
          event.dataTransfer.setData(CARD_DRAG, note.path)
          event.dataTransfer.effectAllowed = 'move'
          onDragStart(note)
        }}
        onDragEnd={onDragEnd}
        className={`rounded-lg border border-stone-200 bg-white p-1 shadow-sm shadow-stone-900/5 transition-opacity duration-[120ms] dark:border-stone-700 dark:bg-stone-950 ${dragged ? 'opacity-40' : ''}`}
      >
        <button
          type="button"
          data-card={note.path}
          onClick={() => onOpen(note)}
          onKeyDown={(event) => {
            const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key]
            if (!event.altKey || !by || readOnly) return
            event.preventDefault()
            onMove(note, neighbourStatus(columns, status, by), true)
          }}
          aria-keyshortcuts={readOnly ? undefined : 'Alt+ArrowLeft Alt+ArrowRight'}
          title={
            readOnly ? note.title : `${note.title} · Drag to another column, or Alt+arrow keys`
          }
          className="flex w-full min-w-0 items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm font-medium transition-colors duration-[120ms] pointer-coarse:min-h-11 hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
        >
          {note.icon && <span aria-hidden="true">{note.icon}</span>}
          <span id={titleId} className="truncate">
            {note.title}
          </span>
        </button>
        {!readOnly && (
          <div className="flex items-center text-xs">
            <span id={statusId} className="sr-only">
              Status
            </span>
            <PropertyMenu
              labelledBy={`${statusId} ${titleId}`}
              value={status}
              options={STATUSES}
              renderValue={(option) => <StatusChip option={option} />}
              onChange={(next) => onMove(note, next, true)}
            />
          </div>
        )}
      </div>
    </li>
  )
}
