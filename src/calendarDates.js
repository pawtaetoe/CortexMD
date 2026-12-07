// Calendar days as `YYYY-MM-DD` strings and times as `HH:MM` (docs/01 §7). Day maths runs on
// UTC timestamps of the calendar fields alone, so no time zone or DST change shifts a date.

const DAY_MS = 86_400_000
// Days a month grid shows: six weeks, so it keeps one height from month to month.
export const MONTH_GRID_DAYS = 42
// Days the agenda lists, from its first.
export const AGENDA_DAYS = 30
// A timed event with no end time lasts an hour.
const DEFAULT_MINUTES = 60
const DAY_MINUTES = 1440

const pad = (number, width = 2) => String(number).padStart(width, '0')

function toUtc(iso) {
  const [year, month, day] = iso.split('-').map(Number)
  const date = new Date(0)
  // Not `Date.UTC(year, …)`, which reads years below 100 as 19xx.
  date.setUTCFullYear(year, month - 1, day)
  return date
}

function fromUtc(date) {
  return `${pad(date.getUTCFullYear(), 4)}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())}`
}

// A real `YYYY-MM-DD` day, as vault-core's `is_date` reads it (so not `2026-02-30`).
export const isDay = (text) => /^\d{4}-\d{2}-\d{2}$/.test(text) && fromUtc(toUtc(text)) === text

// A real `HH:MM` time of day, as vault-core's `is_time` reads it (so not `25:00`).
export const isTime = (text) =>
  /^\d{2}:\d{2}$/.test(text) && Number(text.slice(0, 2)) < 24 && Number(text.slice(3)) < 60

// Today on this device's own calendar.
export function todayIso(now = new Date()) {
  return `${pad(now.getFullYear(), 4)}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`
}

export function addDays(iso, days) {
  const date = toUtc(iso)
  date.setUTCDate(date.getUTCDate() + days)
  return fromUtc(date)
}

// The first of the month `months` after `iso`'s.
export function addMonths(iso, months) {
  const date = toUtc(iso)
  date.setUTCFullYear(date.getUTCFullYear(), date.getUTCMonth() + months, 1)
  return fromUtc(date)
}

// Days from `from` to `to`; negative when `to` comes first.
export function daysBetween(from, to) {
  return Math.round((toUtc(to) - toUtc(from)) / DAY_MS)
}

// 0 for Sunday to 6 for Saturday.
export const weekday = (iso) => toUtc(iso).getUTCDay()

export const sameMonth = (a, b) => a.slice(0, 7) === b.slice(0, 7)

// The day a week starts on for `locale`, 0 (Sunday) to 6; Monday when it can't tell.
export function firstDayOfWeek(locale) {
  try {
    const place = new Intl.Locale(locale)
    const week = place.getWeekInfo?.() ?? place.weekInfo
    if (week?.firstDay) return week.firstDay % 7
  } catch {
    // An unknown locale falls back to Monday, as ISO 8601 has it.
  }
  return 1
}

export function startOfWeek(iso, weekStart) {
  return addDays(iso, -((weekday(iso) - weekStart + 7) % 7))
}

// `count` days from `first`.
export const daysFrom = (first, count) =>
  Array.from({ length: count }, (_, index) => addDays(first, index))

// The month grid holding `iso`: six weeks from the week its month starts in.
export const monthDays = (iso, weekStart) =>
  daysFrom(startOfWeek(addMonths(iso, 0), weekStart), MONTH_GRID_DAYS)

export const weekDays = (iso, weekStart) => daysFrom(startOfWeek(iso, weekStart), 7)

// The days a view shows, as `{ from, to, days }`.
export function viewDays(view, iso, weekStart) {
  const days =
    view === 'month'
      ? monthDays(iso, weekStart)
      : view === 'week'
        ? weekDays(iso, weekStart)
        : daysFrom(iso, AGENDA_DAYS)
  return { from: days[0], to: days.at(-1), days }
}

// Formatters by locale and options, as building one costs far more than using it.
const dayFormats = new Map()

// `iso` in words for `locale`, as `Intl.DateTimeFormat` `options` say.
export function formatDay(iso, locale, options) {
  const key = `${locale}|${JSON.stringify(options)}`
  let format = dayFormats.get(key)
  if (!format) {
    format = new Intl.DateTimeFormat(locale, { ...options, timeZone: 'UTC' })
    dayFormats.set(key, format)
  }
  return format.format(toUtc(iso))
}

// `HH:MM` as `locale` writes a time of day.
export function formatTime(time, locale) {
  const date = new Date(0)
  date.setUTCHours(...time.split(':').map(Number))
  return new Intl.DateTimeFormat(locale, {
    hour: 'numeric',
    minute: '2-digit',
    timeZone: 'UTC',
  }).format(date)
}

// What a view's header names: the month, the week's days, or where the agenda starts.
export function viewTitle(view, iso, weekStart, locale) {
  if (view === 'month') return formatDay(iso, locale, { month: 'long', year: 'numeric' })
  if (view === 'agenda') return `From ${formatDay(iso, locale, { dateStyle: 'medium' })}`
  const days = weekDays(iso, weekStart)
  const format = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' })
  return format.formatRange(toUtc(days[0]), toUtc(days[6]))
}

export const minutesOf = (time) => {
  const [hours, minutes] = time.split(':').map(Number)
  return hours * 60 + minutes
}

export const isMultiDay = (event) => event.end !== event.date

// Events on `iso`, all-day and multi-day ones first, as the index sorts them.
export const eventsOn = (events, iso) =>
  events.filter((event) => event.date <= iso && iso <= event.end)

export const tasksOn = (tasks, iso) => tasks.filter((task) => task.date === iso)

export const taskKey = (task) => `${task.path}:${task.line}`

// Overdue tasks as `loaded`, with `ticks` made here (`taskKey` → done, pending or written):
// - `fresh` (the load saw every tick): a ticked one `shown` that the index dropped stays in
//   sight to undo.
// - Else the load may predate a tick, so every ticked one `shown` keeps its tick.
// By day, page title, page, then line, as the index orders them.
export function keepTicked(loaded, shown, ticks, fresh) {
  const listed = new Set(loaded.map(taskKey))
  const tick = (task) =>
    ticks.has(taskKey(task)) ? { ...task, done: ticks.get(taskKey(task)) } : task
  const ticked = shown
    .filter((task) => !listed.has(taskKey(task)))
    .filter((task) => (fresh ? ticks.get(taskKey(task)) === true : ticks.has(taskKey(task))))
    .map(tick)
  const kept = fresh ? loaded : loaded.map(tick)
  if (!ticked.length) return kept
  const order = (task) => [task.date, task.title, task.path, task.line]
  return [...kept, ...ticked].sort((a, b) => {
    const [x, y] = [order(a), order(b)]
    const at = x.findIndex((value, index) => value !== y[index])
    return at === -1 ? 0 : x[at] < y[at] ? -1 : 1
  })
}

// One day's timed events, placed side by side where they overlap: `{ event, start, end,
// lane, lanes }` in minutes from midnight.
export function timedLayout(events) {
  const placed = events
    .map((event) => {
      const start = minutesOf(event.time)
      const end = event.endTime ? minutesOf(event.endTime) : start + DEFAULT_MINUTES
      return { event, start, end: Math.min(Math.max(end, start + 15), DAY_MINUTES) }
    })
    .sort((a, b) => a.start - b.start || b.end - a.end)
  // Events that overlap, directly or through others, share one set of lanes.
  let group = []
  let groupEnd = -1
  const close = () => {
    const lanes = Math.max(0, ...group.map((item) => item.lane)) + 1
    for (const item of group) item.lanes = lanes
  }
  for (const item of placed) {
    if (item.start >= groupEnd) {
      close()
      group = []
    }
    const laneEnds = group.reduce((ends, other) => {
      ends[other.lane] = Math.max(ends[other.lane] ?? 0, other.end)
      return ends
    }, [])
    const free = laneEnds.findIndex((end) => end <= item.start)
    item.lane = free === -1 ? laneEnds.length : free
    group.push(item)
    groupEnd = Math.max(groupEnd, item.end)
  }
  close()
  return placed
}

// A one-line summary of when an event is, for its label.
export function eventWhen(event, locale) {
  const day = (iso) => formatDay(iso, locale, { dateStyle: 'medium' })
  const span = isMultiDay(event) ? `${day(event.date)} to ${day(event.end)}` : day(event.date)
  if (!event.time) return `${span}, all day`
  const times = event.endTime
    ? `${formatTime(event.time, locale)} to ${formatTime(event.endTime, locale)}`
    : formatTime(event.time, locale)
  return `${span}, ${times}`
}
