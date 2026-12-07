// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  PROPERTY_FIELDS,
  PropertyBar,
  missingProperties,
  presentProperties,
} from '../PropertyBar.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const DATES = ['date', 'end', 'time', 'end_time']
let root, container, onChange

function mount(properties, { shown = DATES, readOnly = false } = {}) {
  const bar = createElement(PropertyBar, {
    properties,
    shown,
    fallbackTitle: 'Offsite',
    titleRef: { current: null },
    onChange,
    onSubmitTitle: () => {},
    readOnly,
  })
  act(() => root.render(createElement(StrictMode, null, bar)))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onChange = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const keys = (list) => list.map(({ key }) => key)
// The field a property row's label names.
const field = (label) => {
  const name = [...container.querySelectorAll('dt label')].find(
    (each) => each.textContent === label,
  )
  return name && document.getElementById(name.htmlFor)
}
const type = (input, value) =>
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
const problem = (input) =>
  document.getElementById(input.getAttribute('aria-describedby') ?? '')?.textContent ?? ''

describe('Event dates as properties', () => {
  it('shows each date key the page has', () => {
    expect(presentProperties({ date: '2026-12-14', time: '09:30', end: '' })).toEqual([
      'date',
      'time',
    ])
  })

  it('offers an end or a time only once there is a date, and an end time after a time', () => {
    expect(keys(missingProperties({}, []))).toContain('date')
    // An added date still empty offers nothing more.
    const undated = keys(missingProperties({ date: null }, ['date']))
    expect(undated.filter((key) => DATES.includes(key))).toEqual([])
    const dated = keys(missingProperties({ date: '2026-12-14' }, ['date']))
    expect(dated).toEqual(expect.arrayContaining(['end', 'time']))
    expect(dated).not.toContain('end_time')
    const timed = { date: '2026-12-14', time: '09:30' }
    expect(keys(missingProperties(timed, ['date', 'time']))).toContain('end_time')
  })

  it('edits each in a labelled date or time picker the Add property menu can focus', () => {
    mount({ date: '2026-12-14', end: '2026-12-16', time: '09:30', end_time: '17:00' })
    expect(DATES.map((key) => container.querySelector(PROPERTY_FIELDS[key]))).toEqual([
      field('Date'),
      field('End date'),
      field('Time'),
      field('End time'),
    ])
    expect([field('Date').type, field('Date').value]).toEqual(['date', '2026-12-14'])
    expect([field('End time').type, field('End time').value]).toEqual(['time', '17:00'])

    type(field('Date'), '2026-12-15')
    expect(onChange).toHaveBeenLastCalledWith('date', '2026-12-15')
    type(field('Time'), '10:00')
    expect(onChange).toHaveBeenLastCalledWith('time', '10:00')
  })

  it('removes a key whose picker is emptied', () => {
    mount({ date: '2026-12-14', time: '09:30' })
    type(field('Time'), '')
    expect(onChange).toHaveBeenLastCalledWith('time', null)
  })

  it('names an end the Calendar skips for coming before the start', () => {
    mount({ date: '2026-12-14', end: '2026-12-13', time: '09:30', end_time: '09:00' })
    expect(field('End date').min).toBe('2026-12-14')
    expect(field('End date').getAttribute('aria-invalid')).toBe('true')
    expect(problem(field('End date'))).toBe('Before the start, so the Calendar skips it.')
    // A one-day event's end time must follow its start time.
    expect(field('End time').min).toBe('09:30')
    expect(problem(field('End time'))).toBe('Not after the start, so the Calendar skips it.')
    expect(field('Date').hasAttribute('aria-invalid')).toBe(false)
  })

  it('names a one-day event’s end time at its start time, but not an end date on its date', () => {
    mount({ date: '2026-12-14', end: '2026-12-14', time: '09:30', end_time: '09:30' })
    expect(field('End date').hasAttribute('aria-invalid')).toBe(false)
    expect(problem(field('End time'))).toBe('Not after the start, so the Calendar skips it.')
  })

  it('names a problem only once the field is left, not while a year is typed', () => {
    // The bar is handed back each value as it is typed.
    mount({ date: '2026-12-14', end: '2026-12-16' })
    act(() => field('End date').focus())
    mount({ date: '2026-12-14', end: '0002-12-16' })
    expect(field('End date').hasAttribute('aria-invalid')).toBe(false)
    act(() => field('End date').blur())
    expect(problem(field('End date'))).toBe('Before the start, so the Calendar skips it.')
  })

  it('lets a multi-day event end at any time on its last day', () => {
    mount({ date: '2026-12-14', end: '2026-12-15', time: '22:00', end_time: '02:00' })
    expect(field('End time').min).toBe('')
    expect(field('End time').hasAttribute('aria-invalid')).toBe(false)
  })

  it('names a value of another shape, which a pick replaces', () => {
    mount({ date: 'next week' })
    expect(field('Date').value).toBe('')
    expect(problem(field('Date'))).toBe('“next week” isn’t a date, so the Calendar skips it.')
    type(field('Date'), '2026-12-21')
    expect(onChange).toHaveBeenLastCalledWith('date', '2026-12-21')
  })

  it('names a date or time of the right shape that doesn’t exist', () => {
    mount({ date: '2026-02-30', time: '25:00' })
    expect(field('Date').value).toBe('')
    expect(problem(field('Date'))).toBe('“2026-02-30” isn’t a date, so the Calendar skips it.')
    expect(problem(field('Time'))).toBe('“25:00” isn’t a time, so the Calendar skips it.')
    // Not a minimum either.
    expect(field('End date').min).toBe('')
  })

  it('shows the dates as text in a read-only vault', () => {
    mount({ date: '2026-12-14', time: '09:30', end: 'soon' }, { readOnly: true })
    expect(container.querySelector('input:not([aria-label="Title"])')).toBeNull()
    const values = [...container.querySelectorAll('dd')].map((each) => each.textContent)
    const locale = navigator.language
    const day = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' })
    const clock = new Intl.DateTimeFormat(locale, {
      hour: 'numeric',
      minute: '2-digit',
      timeZone: 'UTC',
    })
    expect(values).toEqual([
      day.format(Date.UTC(2026, 11, 14)),
      'soon',
      clock.format(Date.UTC(1970, 0, 1, 9, 30)),
      'Empty',
    ])
  })

  it('shows a date or time that doesn’t exist as typed in a read-only vault', () => {
    mount({ date: '2026-02-30', time: '24:00' }, { readOnly: true, shown: ['date', 'time'] })
    const values = [...container.querySelectorAll('dd')].map((each) => each.textContent)
    expect(values).toEqual(['2026-02-30', '24:00'])
  })
})
