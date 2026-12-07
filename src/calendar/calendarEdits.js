import { addDays, daysBetween, isMultiDay } from './calendarDates.js'
import { createNote, createSubPage, editProperties, errorMessage } from '../vault/vault.js'

// A new event page titled `title` on `date`, at `time` to `endTime` (both optional, `HH:MM`),
// at the top level or inside the page at `parent`, made with its dates in one write.
// Resolves to the page as `{ path, title }`.
export async function createEvent({ title, date, time, endTime, parent }) {
  const properties = { date }
  if (time) properties.time = time
  if (time && endTime) properties.end_time = endTime
  return parent ? createSubPage(parent, title, properties) : createNote(title, properties)
}

// Moves an event to start on `date`, keeping its length; resolves to whether it moved.
// A one-day event loses any `end` key, so an old or ignored `end` can't stretch it later.
export async function moveEvent(event, date) {
  const shift = daysBetween(event.date, date)
  if (shift === 0) return false
  const end = isMultiDay(event) ? addDays(event.end, shift) : null
  try {
    await editProperties(event.path, [
      ['date', date],
      ['end', end],
    ])
  } catch (error) {
    throw new Error(`“${event.title}” wasn’t moved. ${errorMessage(error)}`)
  }
  return true
}
