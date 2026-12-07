import {
  eventWhen,
  eventsOn,
  formatDay,
  formatTime,
  isMultiDay,
  sameMonth,
  tasksOn,
  timedLayout,
} from './calendarDates.js'

// The drag data type of a calendar event, so other drags (files, pages) are ignored.
const EVENT_DRAG = 'application/x-cortex-event'
// Items a month day shows before "N more".
const MONTH_DAY_ITEMS = 3
const HOURS = Array.from({ length: 24 }, (_, hour) => hour)
// The week's all-day row, as an hour.
export const ALL_DAY = -1

// The key a focusable cell is found by: a day, or a day's hour in the week.
export const cellKey = (day, hour = null) =>
  hour === null ? day : `${day}T${hour === ALL_DAY ? 'all' : hour}`

const hourTime = (hour) => `${String(hour).padStart(2, '0')}:00`

// The start time a new event made from a cell gets: its hour, none for a day or all day.
export const cellTime = (hour) => (hour === null || hour === ALL_DAY ? '' : hourTime(hour))

// Whether a placed timed event runs during `hour`.
const duringHour = (placed, hour) => placed.start < (hour + 1) * 60 && placed.end > hour * 60

const names = (cal, list) => new Intl.ListFormat(cal.locale).format(list)

// What a day cell reads out: its date, today, and its events and tasks by name.
function dayLabel(day, cal, items) {
  const parts = [formatDay(day, cal.locale, { dateStyle: 'full' })]
  if (day === cal.today) parts.push('today')
  const events = items.filter((entry) => entry.kind === 'event').map(({ item }) => item.title)
  const tasks = items.filter((entry) => entry.kind === 'task').map(({ item }) => item.text)
  if (events.length) {
    parts.push(
      `${events.length} ${events.length === 1 ? 'event' : 'events'}: ${names(cal, events)}`,
    )
  }
  if (tasks.length) {
    parts.push(`${tasks.length} ${tasks.length === 1 ? 'task' : 'tasks'}: ${names(cal, tasks)}`)
  }
  return parts.join(', ')
}

// A day's events, then its tasks, as one list of `{ kind, item }`.
function dayItems(cal, day, keepEvent = () => true) {
  return [
    ...eventsOn(cal.events, day)
      .filter(keepEvent)
      .map((item) => ({ kind: 'event', item })),
    ...tasksOn(cal.tasks, day).map((item) => ({ kind: 'task', item })),
  ]
}

// Arrow keys, Home/End and Page Up/Down move between cells; Enter or Space starts an event.
// `step` is how far Up/Down go: a week of days, or an hour (null) in the week's time grid.
function onCellKey(event, cal, day, hour, step) {
  if (event.target !== event.currentTarget) return
  const at = hour ?? null
  const moves = {
    ArrowLeft: [-1, at],
    ArrowRight: [1, at],
    Home: [-cal.weekdayIndex(day), at],
    End: [6 - cal.weekdayIndex(day), at],
    PageUp: [cal.view === 'month' ? 'month-' : -7, at],
    PageDown: [cal.view === 'month' ? 'month+' : 7, at],
  }
  if (step === 7) {
    moves.ArrowUp = [-7, at]
    moves.ArrowDown = [7, at]
  } else {
    moves.ArrowUp = [0, Math.max(ALL_DAY, at - 1)]
    moves.ArrowDown = [0, Math.min(23, at + 1)]
  }
  const move = moves[event.key]
  if (move) {
    event.preventDefault()
    cal.moveFocus(move[0], move[1])
  } else if (event.key === 'Enter' || event.key === ' ') {
    event.preventDefault()
    cal.newEvent(day, at, event.currentTarget)
  }
}

// Props that make a cell a place to drop an event dragged onto `day`.
function dropProps(cal, day) {
  if (!cal.drag.event) return {}
  return {
    onDragOver: (event) => {
      event.preventDefault()
      event.dataTransfer.dropEffect = 'move'
      cal.drag.over(day)
    },
    onDrop: (event) => {
      event.preventDefault()
      cal.drag.drop(day)
    },
  }
}

// A cell's look: today, the drop target and focus.
function cellTone(cal, day) {
  const target = cal.drag.target === day
  return target
    ? 'bg-indigo-50 ring-1 ring-indigo-300 ring-inset dark:bg-indigo-950/60 dark:ring-indigo-700'
    : ''
}

// The day of the month, in a filled circle on today.
function DayNumber({ day, cal, muted }) {
  const today = day === cal.today
  return (
    <span
      aria-hidden="true"
      className={`flex size-6 items-center justify-center rounded-full text-xs ${
        today
          ? 'bg-indigo-600 font-semibold text-white'
          : muted
            ? 'text-stone-400 dark:text-stone-500'
            : 'text-stone-700 dark:text-stone-300'
      }`}
    >
      {Number(day.slice(8))}
    </span>
  )
}

// An event or task shown on `day`; events drag to another day, and Alt+←/→ (a day) or Alt+↑/↓
// (a week) move them from the keyboard. `timed`: a block in the week's hours, its time on top.
// `tabbable`: in the cursor's cell, so Tab goes from the cell to it; the rest skip Tab.
function CalendarItem({ entry, day, cal, tabbable, timed = false }) {
  const { kind, item } = entry
  const tabIndex = tabbable ? 0 : -1
  if (kind === 'task') {
    return (
      <button
        type="button"
        data-chip
        tabIndex={tabIndex}
        onClick={() => cal.open(item)}
        aria-label={`Task: ${item.text}, ${item.done ? 'done' : 'not done'}, in ${item.title}${cal.sideWords(item)}`}
        title={[item.text, item.title, cal.side(item)].filter(Boolean).join(' · ')}
        className={`${chip} truncate text-stone-600 dark:text-stone-300 ${item.done ? 'line-through decoration-stone-400' : ''}`}
      >
        <span aria-hidden="true" className="mr-1">
          {item.done ? '☑' : '☐'}
        </span>
        {item.text}
      </button>
    )
  }
  const dragging = cal.drag.event?.path === item.path
  return (
    // The wrapper lifts: WebKit does not reliably drag a button.
    <div
      draggable={!cal.readOnly}
      onDragStart={(event) => {
        event.dataTransfer.setData(EVENT_DRAG, item.path)
        event.dataTransfer.effectAllowed = 'move'
        cal.drag.start(item, day)
      }}
      onDragEnd={cal.drag.end}
      className={`min-w-0 transition-opacity duration-[120ms] ${timed ? 'h-full' : ''} ${dragging ? 'opacity-40' : ''}`}
    >
      <button
        type="button"
        data-chip
        data-event={item.path}
        tabIndex={tabIndex}
        onClick={() => cal.open(item)}
        onKeyDown={(event) => {
          const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[event.key]
          if (!event.altKey || !by || cal.readOnly) return
          event.preventDefault()
          event.stopPropagation()
          cal.shiftEvent(item, by)
        }}
        aria-label={`${item.title}${cal.sideWords(item)}, ${eventWhen(item, cal.locale)}`}
        title={[
          item.title,
          cal.side(item),
          !cal.readOnly && 'Drag to another day, or Alt+arrow keys',
        ]
          .filter(Boolean)
          .join(' · ')}
        className={`${chip} bg-indigo-50 text-indigo-950 hover:bg-indigo-100 dark:bg-indigo-950/70 dark:text-indigo-100 dark:hover:bg-indigo-900 ${
          timed ? 'h-full overflow-hidden border-l-2 border-indigo-400' : 'truncate'
        }`}
      >
        {item.time && (
          <span className={`mr-1 text-indigo-700 dark:text-indigo-300 ${timed ? 'block' : ''}`}>
            {formatTime(item.time, cal.locale)}
          </span>
        )}
        {item.icon && (
          <span aria-hidden="true" className="mr-1">
            {item.icon}
          </span>
        )}
        {item.title}
      </button>
    </div>
  )
}

// Six weeks of days; a click or Enter on a day makes an event there.
export function MonthGrid({ cal, days, anchor }) {
  const weeks = Array.from({ length: days.length / 7 }, (_, week) =>
    days.slice(week * 7, week * 7 + 7),
  )
  return (
    <div
      role="grid"
      aria-label={formatDay(anchor, cal.locale, { month: 'long', year: 'numeric' })}
      aria-readonly={cal.readOnly || undefined}
      className="flex min-h-0 flex-1 flex-col"
    >
      <div role="row" className="grid grid-cols-7 border-b border-stone-200 dark:border-stone-800">
        {weeks[0].map((day) => (
          <div
            key={day}
            role="columnheader"
            aria-label={formatDay(day, cal.locale, { weekday: 'long' })}
            className="px-2 py-1.5 text-xs font-medium text-stone-500 dark:text-stone-400"
          >
            {formatDay(day, cal.locale, { weekday: 'short' })}
          </div>
        ))}
      </div>
      {weeks.map((week) => (
        <div
          key={week[0]}
          role="row"
          className="grid min-h-0 flex-1 grid-cols-7 border-b border-stone-200 last:border-b-0 dark:border-stone-800"
        >
          {week.map((day) => {
            const items = dayItems(cal, day)
            const hidden = items.length - MONTH_DAY_ITEMS
            const current = cal.cursor === day
            return (
              <div
                key={day}
                role="gridcell"
                data-cell={cellKey(day)}
                tabIndex={current ? 0 : -1}
                aria-label={dayLabel(day, cal, items)}
                aria-current={day === cal.today ? 'date' : undefined}
                onClick={(event) =>
                  !event.target.closest('[data-chip]') &&
                  cal.newEvent(day, null, event.currentTarget)
                }
                onKeyDown={(event) => onCellKey(event, cal, day, null, 7)}
                {...dropProps(cal, day)}
                className={`flex min-h-20 min-w-0 flex-col gap-0.5 border-r border-stone-200 p-1 outline-none transition-colors duration-[120ms] last:border-r-0 focus-visible:ring-2 focus-visible:ring-indigo-400 focus-visible:ring-inset dark:border-stone-800 ${
                  cal.readOnly ? '' : 'cursor-pointer hover:bg-stone-50 dark:hover:bg-stone-900'
                } ${cellTone(cal, day)}`}
              >
                <DayNumber day={day} cal={cal} muted={!sameMonth(day, anchor)} />
                {items.slice(0, MONTH_DAY_ITEMS).map((entry) => (
                  <CalendarItem
                    key={itemKey(entry)}
                    entry={entry}
                    day={day}
                    cal={cal}
                    tabbable={current}
                  />
                ))}
                {hidden > 0 && (
                  <button
                    type="button"
                    data-chip
                    tabIndex={current ? 0 : -1}
                    onClick={() => cal.showWeek(day)}
                    className="rounded px-1.5 text-left text-xs text-stone-500 hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800"
                  >
                    {hidden} more
                  </button>
                )}
              </div>
            )
          })}
        </div>
      ))}
    </div>
  )
}

const itemKey = ({ kind, item }) => `${kind}:${item.path}:${item.line ?? ''}`

// Seven days: their all-day events and tasks in a row on top, then each hour; a click or
// Enter on an hour makes an event at that time.
export function WeekGrid({ cal, days, scroller }) {
  const timed = (event) => event.time && !isMultiDay(event)
  const layouts = days.map((day) => timedLayout(eventsOn(cal.events, day).filter(timed)))
  // The timed events running during a day's hour, by title.
  const during = (index, hour) =>
    layouts[index].filter((placed) => duringHour(placed, hour)).map(({ event }) => event.title)
  return (
    <div
      role="grid"
      aria-label={`Week of ${formatDay(days[0], cal.locale, { dateStyle: 'long' })}`}
      aria-readonly={cal.readOnly || undefined}
      className="flex min-h-0 flex-1 flex-col"
    >
      <div role="row" className={`${weekColumns} border-b border-stone-200 dark:border-stone-800`}>
        <span role="columnheader" aria-label="Time" />
        {days.map((day) => (
          <div
            key={day}
            role="columnheader"
            aria-label={formatDay(day, cal.locale, { dateStyle: 'full' })}
            aria-current={day === cal.today ? 'date' : undefined}
            className="flex items-center gap-1.5 px-2 py-1.5 text-xs font-medium text-stone-500 dark:text-stone-400"
          >
            {formatDay(day, cal.locale, { weekday: 'short' })}
            <DayNumber day={day} cal={cal} />
          </div>
        ))}
      </div>
      <div role="row" className={`${weekColumns} border-b border-stone-200 dark:border-stone-800`}>
        <span
          role="rowheader"
          className="px-2 py-1.5 text-right text-xs text-stone-500 dark:text-stone-400"
        >
          All day
        </span>
        {days.map((day) => {
          const items = dayItems(cal, day, (event) => !timed(event))
          const current = cal.cursor === day && cal.hour === ALL_DAY
          return (
            <div
              key={day}
              role="gridcell"
              data-cell={cellKey(day, ALL_DAY)}
              tabIndex={current ? 0 : -1}
              aria-label={`All day, ${dayLabel(day, cal, items)}`}
              onClick={(event) =>
                !event.target.closest('[data-chip]') &&
                cal.newEvent(day, ALL_DAY, event.currentTarget)
              }
              onKeyDown={(event) => onCellKey(event, cal, day, ALL_DAY, 1)}
              {...dropProps(cal, day)}
              className={`flex min-h-9 min-w-0 flex-col gap-0.5 border-l border-stone-200 p-1 outline-none focus-visible:ring-2 focus-visible:ring-indigo-400 focus-visible:ring-inset dark:border-stone-800 ${
                cal.readOnly ? '' : 'cursor-pointer'
              } ${cellTone(cal, day)}`}
            >
              {items.map((entry) => (
                <CalendarItem
                  key={itemKey(entry)}
                  entry={entry}
                  day={day}
                  cal={cal}
                  tabbable={current}
                />
              ))}
            </div>
          )
        })}
      </div>
      <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto">
        {/* One box for the hours and the events over them, so both span all 24 hours. */}
        <div className="relative">
          {HOURS.map((hour) => (
            <div key={hour} role="row" className={weekColumns}>
              <span
                role="rowheader"
                className="-mt-2 h-12 pr-2 text-right text-xs text-stone-500 dark:text-stone-400"
              >
                {hour > 0 && formatTime(hourTime(hour), cal.locale)}
              </span>
              {days.map((day, index) => {
                const titles = during(index, hour)
                const label = [
                  formatDay(day, cal.locale, { dateStyle: 'full' }),
                  formatTime(hourTime(hour), cal.locale),
                  ...(titles.length ? [names(cal, titles)] : []),
                ]
                return (
                  <div
                    key={day}
                    role="gridcell"
                    data-cell={cellKey(day, hour)}
                    data-hour={hour}
                    tabIndex={cal.cursor === day && cal.hour === hour ? 0 : -1}
                    aria-label={label.join(', ')}
                    onClick={(event) => cal.newEvent(day, hour, event.currentTarget)}
                    onKeyDown={(event) => onCellKey(event, cal, day, hour, 1)}
                    {...dropProps(cal, day)}
                    className={`h-12 border-t border-l border-stone-100 outline-none focus-visible:ring-2 focus-visible:ring-indigo-400 focus-visible:ring-inset dark:border-stone-800/70 ${
                      cal.readOnly ? '' : 'cursor-pointer hover:bg-stone-50 dark:hover:bg-stone-900'
                    } ${cellTone(cal, day)}`}
                  />
                )
              })}
            </div>
          ))}
          {/* Timed events over the hours, placed by their times; drags pass to the hours. */}
          <div className={`pointer-events-none absolute inset-0 ${weekColumns}`}>
            <span />
            {days.map((day, index) => (
              <div key={day} className="relative" {...dropProps(cal, day)}>
                {layouts[index].map((placed) => (
                  <div
                    key={placed.event.path}
                    className="pointer-events-auto absolute px-0.5"
                    style={{
                      top: `${(placed.start / 1440) * 100}%`,
                      height: `${((placed.end - placed.start) / 1440) * 100}%`,
                      left: `${(placed.lane / placed.lanes) * 100}%`,
                      width: `${100 / placed.lanes}%`,
                    }}
                  >
                    <CalendarItem
                      entry={{ kind: 'event', item: placed.event }}
                      day={day}
                      cal={cal}
                      tabbable={cal.cursor === day && duringHour(placed, cal.hour)}
                      timed
                    />
                  </div>
                ))}
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  )
}

const weekColumns = 'grid grid-cols-[4rem_repeat(7,minmax(0,1fr))]'

const chip =
  'block w-full rounded px-1.5 py-0.5 text-left text-xs transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-indigo-400'
