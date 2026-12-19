// Calendar days as `YYYY-MM-DD` strings (docs/01 §7). Day maths runs on UTC timestamps of the
// calendar fields alone, so no time zone or DST change shifts a date.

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

// Today on this device's own calendar.
export function todayIso(now = new Date()) {
  return `${pad(now.getFullYear(), 4)}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`
}
