import { useEffect, useId, useRef, useState } from 'react'
import { FlipGroup } from '../ui/FlipGroup.jsx'
import { neighbourStatus } from './folderRows.js'

const CARD_DRAG = 'application/x-cortexmd-card'
const NO_MOVES = []

// Cards in columns, each column named in words, never by colour alone (docs/03 §4 item 3).
// A card moves to another column by dragging it, by Alt+←/→ on it, or by a menu of its own
// (the way on a touch screen, where nothing drags). Cards slide to their new places (FLIP).
// On a phone the columns are a sideways swipe, one at a time.
// - `columns`: `[{ value, heading, items }]`, `heading` the column's name as shown.
// - `itemKey(item)`, `columnOf(item)`: a card's key, and the `value` of its column.
// - `renderCard(item, titleId)`: what the card's button shows, its title under `titleId`;
//   `cardTitle(item)` that title as text.
// - `renderControls(item, { titleId, move })` (optional): shown under the button, such as
//   a status menu; `move(value)` moves the card there, keeping focus on it.
// - `onMove(item, value)`: the card was moved to another column. `readOnly` stops moves.
// - `nouns`: what a card is, one and many, for the counts screen readers hear.
export function Board({
  columns,
  itemKey,
  columnOf,
  readOnly,
  onOpen,
  onMove,
  renderCard,
  renderControls,
  cardTitle,
  nouns,
}) {
  const [dragging, setDragging] = useState(null)
  const [target, setTarget] = useState(null)
  const board = useRef(null)
  // A card moved from the keyboard or its menu keeps focus, in its new column.
  const follow = useRef(null)
  useEffect(() => {
    const key = follow.current
    if (!key) return
    const card = board.current?.querySelector(`[data-card="${CSS.escape(key)}"]`)
    if (!card) return
    follow.current = null
    card.focus()
  }, [columns])

  const move = (item, value, keepFocus = false) => {
    if (value === null || value === columnOf(item)) return
    if (keepFocus) follow.current = itemKey(item)
    onMove(item, value)
  }
  const endDrag = () => {
    setDragging(null)
    setTarget(null)
  }
  const card = {
    columns,
    itemKey,
    columnOf,
    readOnly,
    onOpen,
    onMove: move,
    onDragStart: setDragging,
    onDragEnd: endDrag,
    renderCard,
    renderControls,
    cardTitle,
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
            nouns={nouns}
            dropping={Boolean(dragging) && !readOnly}
            targeted={target === column.value}
            onOver={() => setTarget(column.value)}
            onDrop={() => {
              if (dragging) move(dragging, column.value)
              endDrag()
            }}
            draggingKey={dragging && itemKey(dragging)}
            card={card}
          />
        ))}
      </FlipGroup>
    </div>
  )
}

function Column({ column, nouns, dropping, targeted, onOver, onDrop, draggingKey, card }) {
  const headingId = useId()
  const drop = dropping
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
  const count = column.items.length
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
        {column.heading}
        <span className="text-stone-500 dark:text-stone-400">
          {count}
          <span className="sr-only"> {count === 1 ? nouns[0] : nouns[1]}</span>
        </span>
      </h2>
      <ul className="flex min-h-16 flex-col gap-2 overflow-y-auto px-2 pb-2">
        {column.items.map((item) => (
          <Card
            key={card.itemKey(item)}
            item={item}
            dragged={draggingKey === card.itemKey(item)}
            {...card}
          />
        ))}
      </ul>
    </section>
  )
}

function Card({
  item,
  columns,
  itemKey,
  columnOf,
  readOnly,
  dragged,
  onOpen,
  onMove,
  onDragStart,
  onDragEnd,
  renderCard,
  renderControls,
  cardTitle,
}) {
  const titleId = useId()
  const key = itemKey(item)
  const title = cardTitle(item)
  return (
    <li data-flip={key}>
      {/* The wrapper lifts: WebKit does not reliably drag a button. */}
      <div
        draggable={!readOnly}
        onDragStart={(event) => {
          event.dataTransfer.setData(CARD_DRAG, key)
          event.dataTransfer.effectAllowed = 'move'
          onDragStart(item)
        }}
        onDragEnd={onDragEnd}
        className={`rounded-lg border border-stone-200 bg-white p-1 shadow-sm shadow-stone-900/5 transition-opacity duration-[120ms] dark:border-stone-700 dark:bg-stone-950 ${dragged ? 'opacity-40' : ''}`}
      >
        <button
          type="button"
          data-card={key}
          onClick={() => onOpen(item)}
          onKeyDown={(event) => {
            const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key]
            if (!event.altKey || !by || readOnly) return
            event.preventDefault()
            onMove(item, neighbourStatus(columns, columnOf(item), by), true)
          }}
          aria-keyshortcuts={readOnly ? undefined : 'Alt+ArrowLeft Alt+ArrowRight'}
          title={readOnly ? title : `${title} · Drag to another column, or Alt+arrow keys`}
          className="flex w-full min-w-0 items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm font-medium transition-colors duration-[120ms] pointer-coarse:min-h-11 hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
        >
          {renderCard(item, titleId)}
        </button>
        {!readOnly &&
          renderControls?.(item, { titleId, move: (value) => onMove(item, value, true) })}
      </div>
    </li>
  )
}
