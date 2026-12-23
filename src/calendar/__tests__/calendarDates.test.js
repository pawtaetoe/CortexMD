import { describe, expect, it } from 'vitest'
import { isDay, todayIso } from '../calendarDates.js'

describe('calendar days', () => {
  it('tells real days from ones of the right shape that don’t exist', () => {
    expect(['2028-02-29', '2026-12-31', '0001-01-01'].filter(isDay)).toHaveLength(3)
    for (const text of ['2026-02-29', '2026-02-30', '2026-13-01', '2026-00-10', '2026-1-01']) {
      expect(isDay(text), text).toBe(false)
    }
  })

  it('reads today from the device’s own calendar, not UTC', () => {
    expect(todayIso(new Date(2026, 11, 7, 23, 59))).toBe('2026-12-07')
    expect(todayIso(new Date(2026, 11, 8, 0, 1))).toBe('2026-12-08')
  })
})
