import { describe, expect, it } from 'vitest'
import {
  addDays,
  addMonths,
  daysBetween,
  eventWhen,
  eventsOn,
  firstDayOfWeek,
  formatDay,
  isDay,
  isTime,
  keepTicked,
  monthDays,
  timedLayout,
  todayIso,
  viewDays,
  viewTitle,
  weekDays,
} from '../calendarDates.js'

const event = (fields) => ({ path: 'e.md', title: 'E', end: fields.date, ...fields })

describe('calendar day maths', () => {
  it('steps over month, year and leap-day ends', () => {
    expect(addDays('2026-12-31', 1)).toBe('2027-01-01')
    expect(addDays('2028-02-28', 1)).toBe('2028-02-29')
    expect(addDays('2026-02-28', 1)).toBe('2026-03-01')
    expect(addDays('2026-03-01', -1)).toBe('2026-02-28')
    expect(addMonths('2026-12-31', 1)).toBe('2027-01-01')
    expect(addMonths('2026-01-31', -1)).toBe('2025-12-01')
    expect(daysBetween('2026-12-30', '2027-01-02')).toBe(3)
    expect(daysBetween('2027-01-02', '2026-12-30')).toBe(-3)
  })

  it('tells real days and times from ones of the right shape that don’t exist', () => {
    expect(['2028-02-29', '2026-12-31', '0001-01-01'].filter(isDay)).toHaveLength(3)
    for (const text of ['2026-02-29', '2026-02-30', '2026-13-01', '2026-00-10', '2026-1-01']) {
      expect(isDay(text), text).toBe(false)
    }
    expect(['00:00', '23:59'].filter(isTime)).toHaveLength(2)
    for (const text of ['24:00', '25:00', '09:60', '9:30', '09:30:00']) {
      expect(isTime(text), text).toBe(false)
    }
  })

  it('keeps days across the DST change and in years below 100', () => {
    // Clocks change in March and October in much of the world.
    expect(addDays('2026-03-28', 2)).toBe('2026-03-30')
    expect(addDays('2026-10-24', 2)).toBe('2026-10-26')
    expect(addDays('0099-12-31', 1)).toBe('0100-01-01')
  })

  it('reads today from the device’s own calendar, not UTC', () => {
    expect(todayIso(new Date(2026, 11, 7, 23, 59))).toBe('2026-12-07')
    expect(todayIso(new Date(2026, 11, 8, 0, 1))).toBe('2026-12-08')
  })

  it('starts the week where the locale does', () => {
    expect(firstDayOfWeek('en-US')).toBe(0)
    expect(firstDayOfWeek('en-GB')).toBe(1)
    expect(firstDayOfWeek('not a locale')).toBe(1)
  })

  it('shows six whole weeks for a month, from the locale’s first day', () => {
    // 1 December 2026 is a Tuesday.
    const monday = monthDays('2026-12-17', 1)
    expect([monday[0], monday.at(-1), monday.length]).toEqual(['2026-11-30', '2027-01-10', 42])
    const sunday = monthDays('2026-12-17', 0)
    expect([sunday[0], sunday.at(-1)]).toEqual(['2026-11-29', '2027-01-09'])
    expect(weekDays('2026-12-06', 1)).toEqual(daysFromTo('2026-11-30', '2026-12-06'))
    expect(weekDays('2026-12-06', 0)).toEqual(daysFromTo('2026-12-06', '2026-12-12'))
  })

  it('gives each view its range', () => {
    expect(viewDays('week', '2026-12-10', 1)).toMatchObject({
      from: '2026-12-07',
      to: '2026-12-13',
    })
    expect(viewDays('agenda', '2026-12-10', 1)).toMatchObject({
      from: '2026-12-10',
      to: '2027-01-08',
    })
  })

  it('names days and views in the locale’s words, never shifted', () => {
    // ICU versions differ on the comma.
    expect(formatDay('2026-12-10', 'en-GB', { dateStyle: 'full' })).toMatch(
      /^Thursday,? 10 December 2026$/,
    )
    expect(viewTitle('month', '2026-12-10', 1, 'en-GB')).toBe('December 2026')
    expect(viewTitle('week', '2026-12-10', 1, 'en-GB')).toMatch(/^7.+13 Dec 2026$/)
  })

  it('finds the events on a day, multi-day ones on every day they cover', () => {
    const trip = event({ date: '2026-12-09', end: '2026-12-11' })
    const call = event({ date: '2026-12-12', time: '09:00' })
    expect(eventsOn([trip, call], '2026-12-08')).toEqual([])
    expect(eventsOn([trip, call], '2026-12-11')).toEqual([trip])
    expect(eventsOn([trip, call], '2026-12-12')).toEqual([call])
  })

  it('says when an event is', () => {
    expect(eventWhen(event({ date: '2026-12-10' }), 'en-GB')).toBe('10 Dec 2026, all day')
    expect(
      eventWhen(event({ date: '2026-12-10', time: '09:30', endTime: '10:00' }), 'en-GB'),
    ).toMatch(/^10 Dec 2026, 0?9:30 to 10:00$/)
  })
})

describe('timed events in the week', () => {
  const at = (path, time, endTime) => event({ path, date: '2026-12-10', time, endTime })
  const lanes = (events) =>
    timedLayout(events).map(({ event: { path }, start, end, lane, lanes: count }) => [
      path,
      start,
      end,
      lane,
      count,
    ])

  it('sits overlapping events side by side and lets others use the whole column', () => {
    expect(lanes([at('a', '09:00', '10:00'), at('b', '09:30', '10:30'), at('c', '11:00')])).toEqual(
      [
        ['a', 540, 600, 0, 2],
        ['b', 570, 630, 1, 2],
        ['c', 660, 720, 0, 1],
      ],
    )
  })

  it('reuses a lane once its event has ended', () => {
    expect(
      lanes([at('a', '09:00', '12:00'), at('b', '09:00', '10:00'), at('c', '10:00', '11:00')]),
    ).toEqual([
      ['a', 540, 720, 0, 2],
      ['b', 540, 600, 1, 2],
      ['c', 600, 660, 1, 2],
    ])
  })

  it('keeps a late event inside the day', () => {
    expect(lanes([at('a', '23:30')])).toEqual([['a', 1410, 1440, 0, 1]])
  })
})

describe('overdue tasks ticked here', () => {
  const task = (path, line, date, done = false) => ({ path, title: path, line, date, done })
  const keys = (tasks) => tasks.map(({ path, line, done }) => `${path}:${line}${done ? '✓' : ''}`)

  const ticks = (...keys) => new Map(keys.map((key) => [key, true]))

  it('keeps ticked ones the index dropped, in its order', () => {
    const loaded = [task('b', 9, '2026-12-01'), task('b', 3, '2026-12-05')]
    const shown = [
      task('a', 1, '2026-12-05', true),
      task('b', 9, '2026-12-01'),
      task('b', 3, '2026-12-05'),
      task('b', 4, '2026-12-05', true),
    ]
    expect(keys(keepTicked(loaded, shown, ticks('a:1', 'b:4'), true))).toEqual([
      'b:9',
      'a:1✓',
      'b:3',
      'b:4✓',
    ])
  })

  it('takes the index’s word for one it still lists', () => {
    const loaded = [task('a', 1, '2026-12-05')]
    expect(keepTicked(loaded, [task('a', 1, '2026-12-05', true)], ticks(), true)).toBe(loaded)
  })

  it('drops ones the index no longer lists, unless their tick here was written', () => {
    const shown = [task('a', 1, '2026-12-05'), task('a', 2, '2026-12-05', true)]
    expect(keepTicked([], shown, ticks(), true)).toEqual([])
  })

  it('keeps every tick here over a load that may predate it', () => {
    const loaded = [task('a', 1, '2026-12-05')]
    const shown = [task('a', 1, '2026-12-05', true), task('a', 2, '2026-12-05')]
    const pending = new Map([
      ['a:1', true],
      ['a:2', false],
    ])
    expect(keys(keepTicked(loaded, shown, pending, false))).toEqual(['a:1✓', 'a:2'])
  })
})

function daysFromTo(from, to) {
  const days = [from]
  while (days.at(-1) !== to) days.push(addDays(days.at(-1), 1))
  return days
}
