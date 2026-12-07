import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  AGENDA_DAYS,
  addDays,
  addMonths,
  daysBetween,
  firstDayOfWeek,
  formatDay,
  keepTicked,
  taskKey,
  todayIso,
  viewDays,
  viewTitle,
  weekday,
} from './calendarDates.js'
import { createEvent, moveEvent } from './calendarEdits.js'
import { calendarRange, errorMessage, setTaskDone } from '../vault/vault.js'
import { SIDE_LABELS, sideOf } from '../vault/sides.js'
import { CalendarAgenda } from './CalendarAgenda.jsx'
import { MonthGrid, WeekGrid, cellKey, cellTime } from './CalendarGrids.jsx'
import { NewEventDialog } from './NewEventDialog.jsx'
import { SegmentedControl } from '../ui/SegmentedControl.jsx'

const VIEWS = [
  { id: 'month', label: 'Month' },
  { id: 'week', label: 'Week' },
  { id: 'agenda', label: 'Agenda' },
]
// The hour the week's keyboard focus starts on, and the first one in sight.
const START_HOUR = 9
const FIRST_SHOWN_HOUR = 7
// What the arrows beside the title step over, per view.
const STEP_NAMES = {
  month: ['Previous month', 'Next month'],
  week: ['Previous week', 'Next week'],
  agenda: [`Previous ${AGENDA_DAYS} days`, `Next ${AGENDA_DAYS} days`],
}

// Events (pages with a `date`) and dated tasks from the index, by month, week or as an agenda,
// with a count of overdue tasks (docs/03 §4, Calendar). Every change goes through the vault's
// usual writes.
// - `version`: changes when the vault's notes may have, so the range loads again.
// - `onOpen(entry, focus)`: opens an event's or task's page.
// - `onChanged()`: a page was made or changed here; `onNews(text)` reads out what happened.
// - `labelSides`: events and tasks say whether their page is on Server or Local.
// - `today`, `locale`: the device's own unless given (tests).
export function CalendarView({
  version,
  readOnly = false,
  labelSides = false,
  onOpen,
  onChanged,
  onNews,
  today: givenToday,
  locale = navigator.language,
}) {
  const today = givenToday ?? todayIso()
  const weekStart = useMemo(() => firstDayOfWeek(locale), [locale])
  const [view, setView] = useState('month')
  // `anchor`: the day the view is built around; `cursor`, `hour`: the cell the keyboard is on.
  const [place, setPlace] = useState({ anchor: today, cursor: today, hour: START_HOUR })
  const { days, from, to } = useMemo(
    () => viewDays(view, place.anchor, weekStart),
    [view, place.anchor, weekStart],
  )

  const [data, setData] = useState({ status: 'loading', events: [], tasks: [], overdue: [] })
  const [reloads, setReloads] = useState(0)
  // Pages' revs as ticks here left them, for a tick before the index shows them; dropped by a
  // load that started after the last write here ended.
  const revs = useRef(new Map())
  const writesStarted = useRef(0)
  const writesDone = useRef(0)
  // Overdue tasks ticked here (`taskKey` → done) from the tick until it fails, or until a load
  // that saw it lists the task again; a written tick the index dropped stays to undo.
  const ticks = useRef(new Map())
  // The last range keeps showing until the next arrives, so nothing flickers.
  useEffect(() => {
    let current = true
    const writesBefore = writesDone.current
    const startedBefore = writesStarted.current
    calendarRange(from, to, today).then(
      ({ events, tasks, overdue }) => {
        if (!current) return
        if (writesBefore === writesDone.current) revs.current.clear()
        // Sent with no write here pending, and none started since, so it saw every tick.
        const fresh = startedBefore === writesBefore && startedBefore === writesStarted.current
        if (fresh) {
          const listed = new Set(overdue.map(taskKey))
          for (const [key, done] of ticks.current) {
            if (listed.has(key) || !done) ticks.current.delete(key)
          }
        }
        const ticked = new Map(ticks.current)
        setData((shown) => ({
          status: 'ready',
          events,
          tasks,
          overdue: keepTicked(overdue, shown.overdue, ticked, fresh),
        }))
      },
      (error) =>
        current && setData((shown) => ({ ...shown, status: 'error', error: errorMessage(error) })),
    )
    return () => {
      current = false
    }
  }, [from, to, today, version, reloads])
  // A change failed: `{ message }` until dismissed.
  const [problem, setProblem] = useState(null)

  const root = useRef(null)
  // Set by a keyboard move or on opening, so the cursor's cell takes focus once it shows.
  const focusCursor = useRef(true)
  useLayoutEffect(() => {
    if (!focusCursor.current) return
    focusCursor.current = false
    const key = view === 'week' ? cellKey(place.cursor, place.hour) : cellKey(place.cursor)
    root.current?.querySelector(`[data-cell="${key}"]`)?.focus()
  })
  // An event moved from the keyboard then takes focus from its new day's cell, shown at once;
  // asked only once, so a later load never pulls focus to it.
  const focusEvent = useRef(null)
  useEffect(() => {
    if (!focusEvent.current) return
    const path = focusEvent.current
    focusEvent.current = null
    root.current?.querySelector(`[data-event="${CSS.escape(path)}"]`)?.focus()
  }, [data])
  // The week opens at the start of a usual day.
  const scroller = useRef(null)
  useLayoutEffect(() => {
    const row = scroller.current?.querySelector(`[data-hour="${FIRST_SHOWN_HOUR}"]`)
    if (view === 'week' && row) scroller.current.scrollTop = row.offsetTop
  }, [view])

  // Moves the keyboard to another cell, `by` days away (or 'month-' / 'month+'), at `hour`.
  const moveFocus = (by, hour) => {
    setPlace((current) => {
      const byMonth = by === 'month-' || by === 'month+'
      const cursor = byMonth
        ? addMonths(current.cursor, by === 'month-' ? -1 : 1)
        : addDays(current.cursor, by)
      // A day still in sight keeps the view; Page Up/Down always turn the month.
      const shown = !byMonth && viewDays(view, current.anchor, weekStart).days.includes(cursor)
      return { anchor: shown ? current.anchor : cursor, cursor, hour: hour ?? current.hour }
    })
    focusCursor.current = true
  }

  // Changes run one after another, so each starts from the page as the last one left it.
  const writes = useRef(Promise.resolve())
  const write = (change) => {
    writesStarted.current += 1
    writes.current = writes.current.then(async () => {
      try {
        await change()
      } catch (error) {
        setProblem({ message: errorMessage(error) })
      } finally {
        writesDone.current += 1
        onChanged()
        setReloads((count) => count + 1)
      }
    })
  }

  const dayName = (day) =>
    formatDay(day, locale, { weekday: 'long', day: 'numeric', month: 'long' })
  const move = (event, day) => {
    const shift = daysBetween(event.date, day)
    if (!shift) return
    // Shown at its new place at once.
    setData((shown) => ({
      ...shown,
      events: shown.events.map((item) =>
        item.path === event.path ? { ...item, date: day, end: addDays(item.end, shift) } : item,
      ),
    }))
    write(async () => {
      await moveEvent(event, day)
      onNews(`Moved ${event.title} to ${dayName(day)}`)
    })
  }
  const tick = (task, done) => {
    const key = taskKey(task)
    const ticked = (items) =>
      items.map((item) => (taskKey(item) === key ? { ...item, done } : item))
    setData((shown) => ({ ...shown, tasks: ticked(shown.tasks), overdue: ticked(shown.overdue) }))
    if (task.date < today) ticks.current.set(key, done)
    write(async () => {
      const rev = revs.current.get(task.path) ?? task.rev
      // A failed tick starts the next from the index again.
      revs.current.delete(task.path)
      const next = await setTaskDone(task.path, rev, task.line, done).catch((error) => {
        // The index's word stands; a later tick of the same task keeps its own.
        if (ticks.current.get(key) === done) ticks.current.delete(key)
        throw error
      })
      revs.current.set(task.path, next)
      // Overdue tasks kept after their tick untick from the page as it is now.
      setData((shown) => ({
        ...shown,
        overdue: shown.overdue.map((item) =>
          item.path === task.path ? { ...item, rev: next } : item,
        ),
      }))
      onNews(`${done ? 'Ticked' : 'Unticked'} ${task.text}`)
    })
  }

  // `{ day, time, anchor, opener }` while a new event is being made.
  const [creating, setCreating] = useState(null)
  const closeCreating = useCallback(() => {
    creating?.opener.focus()
    setCreating(null)
  }, [creating])
  // `from`: the day the dragged event's chip was picked up on.
  const [drag, setDrag] = useState({ event: null, from: null, target: null })
  const cal = {
    view,
    locale,
    today,
    readOnly,
    events: data.events,
    tasks: data.tasks,
    overdue: data.overdue,
    cursor: place.cursor,
    hour: place.hour,
    weekdayIndex: (day) => (weekday(day) - weekStart + 7) % 7,
    moveFocus,
    open: (item) => onOpen({ path: item.path, title: item.title }, 'body'),
    // The side an item's page is on, as shown, else null.
    side: (item) => (labelSides ? SIDE_LABELS[sideOf(item.path)] : null),
    // ", on Server" for screen readers, else ''.
    sideWords: (item) => (labelSides ? `, on ${SIDE_LABELS[sideOf(item.path)]}` : ''),
    // `hour`: the clicked week cell's (ALL_DAY for the all-day row), null in Month.
    newEvent: (day, hour, opener) => {
      if (readOnly) return
      setPlace((current) => ({ ...current, cursor: day, hour: hour ?? current.hour }))
      const { left, top, bottom } = opener.getBoundingClientRect()
      setCreating({ day, time: cellTime(hour), opener, anchor: { left, top, bottom } })
    },
    showWeek: (day) => {
      setView('week')
      setPlace((current) => ({ ...current, anchor: day, cursor: day }))
    },
    // The cursor and view follow the event, so it stays in sight with focus (its day's cell
    // when hidden under "N more").
    shiftEvent: (event, by) => {
      const day = addDays(event.date, by)
      focusCursor.current = true
      focusEvent.current = event.path
      setPlace((current) => {
        const shown = viewDays(view, current.anchor, weekStart).days.includes(day)
        return { ...current, anchor: shown ? current.anchor : day, cursor: day }
      })
      move(event, day)
    },
    tick,
    drag: {
      event: drag.event,
      target: drag.target,
      start: (event, from) => setDrag({ event, from, target: null }),
      end: () => setDrag({ event: null, from: null, target: null }),
      over: (day) =>
        setDrag((current) => (current.target === day ? current : { ...current, target: day })),
      // Moves by as many days as the chip was carried, whichever of its days it was on.
      drop: (day) => {
        const { event, from } = drag
        setDrag({ event: null, from: null, target: null })
        if (event) move(event, addDays(event.date, daysBetween(from, day)))
      },
    },
  }

  const step = (direction) =>
    setPlace((current) => {
      if (view === 'month') {
        const anchor = addMonths(current.anchor, direction)
        return { ...current, anchor, cursor: anchor }
      }
      const by = (view === 'week' ? 7 : AGENDA_DAYS) * direction
      return {
        ...current,
        anchor: addDays(current.anchor, by),
        cursor: addDays(current.cursor, by),
      }
    })
  const [previousName, nextName] = STEP_NAMES[view]
  const overdueCount = data.overdue.filter((task) => !task.done).length
  return (
    <section ref={root} aria-label="Calendar" className="view-enter flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2 px-6 pt-5 pb-3">
        <h1
          aria-live="polite"
          className="min-w-0 flex-1 truncate text-xl font-semibold tracking-tight"
        >
          {viewTitle(view, place.anchor, weekStart, locale)}
        </h1>
        {overdueCount > 0 && (
          <button
            type="button"
            title="Show overdue tasks in the Agenda"
            onClick={() => {
              setView('agenda')
              setPlace((current) => ({ ...current, anchor: today, cursor: today }))
            }}
            className="h-8 rounded-full bg-red-50 px-3 text-sm font-medium text-red-800 transition-colors duration-[120ms] hover:bg-red-100 focus-visible:outline-2 focus-visible:outline-red-500 dark:bg-red-950 dark:text-red-200 dark:hover:bg-red-900"
          >
            {overdueCount} overdue
          </button>
        )}
        <div className="flex items-center gap-1">
          <button
            type="button"
            aria-label={previousName}
            title={previousName}
            onClick={() => step(-1)}
            className={navButton}
          >
            <span aria-hidden="true">‹</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setPlace((current) => ({ ...current, anchor: today, cursor: today }))
              focusCursor.current = true
            }}
            className={`${navButton} px-2.5`}
          >
            Today
          </button>
          <button
            type="button"
            aria-label={nextName}
            title={nextName}
            onClick={() => step(1)}
            className={navButton}
          >
            <span aria-hidden="true">›</span>
          </button>
        </div>
        <div className="w-60">
          <SegmentedControl
            label="Calendar view"
            options={VIEWS}
            value={view}
            onChange={(id) => {
              setView(id)
              setPlace((current) => ({ ...current, anchor: current.cursor }))
            }}
          />
        </div>
      </header>
      {data.status === 'error' && (
        <Alert
          message={`Couldn’t load the calendar. ${data.error}`}
          action="Retry"
          onAction={() => setReloads((count) => count + 1)}
        />
      )}
      {problem && (
        <Alert message={problem.message} action="Dismiss" onAction={() => setProblem(null)} />
      )}
      {view === 'month' && <MonthGrid cal={cal} days={days} anchor={place.anchor} />}
      {view === 'week' && <WeekGrid cal={cal} days={days} scroller={scroller} />}
      {view === 'agenda' && (
        <CalendarAgenda cal={cal} days={days} loading={data.status === 'loading'} />
      )}
      {creating && (
        <NewEventDialog
          anchor={creating.anchor}
          opener={creating.opener}
          date={creating.day}
          time={creating.time}
          locale={locale}
          onClose={closeCreating}
          onCreate={async (details) => {
            const page = await createEvent({ ...details, date: creating.day })
            onNews(`Added ${page.title} on ${dayName(creating.day)}`)
            closeCreating()
            onChanged()
            setReloads((count) => count + 1)
          }}
        />
      )}
    </section>
  )
}

// A problem above the calendar, with one way out.
function Alert({ message, action, onAction }) {
  return (
    <div
      role="alert"
      className="mx-6 mb-3 flex items-center gap-3 rounded-lg border border-red-200 bg-red-50 px-4 py-2.5 text-sm text-red-900 dark:border-red-900 dark:bg-red-950 dark:text-red-100"
    >
      <span aria-hidden="true">⚠</span>
      <span className="min-w-0 flex-1">{message}</span>
      <button
        type="button"
        onClick={onAction}
        className="rounded-md px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-red-100 focus-visible:outline-2 focus-visible:outline-red-500 dark:hover:bg-red-900"
      >
        {action}
      </button>
    </div>
  )
}

const navButton =
  'flex h-8 min-w-8 items-center justify-center rounded-md border border-stone-200 text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:border-stone-700 dark:hover:bg-stone-800'
