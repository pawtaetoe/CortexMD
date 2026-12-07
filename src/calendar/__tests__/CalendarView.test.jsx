// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CalendarView } from '../CalendarView.jsx'
import { calendarRange, createNote, editProperties, setTaskDone } from '../../vault/vault.js'

vi.mock('../../vault/vault.js', () => ({
  calendarRange: vi.fn(),
  setTaskDone: vi.fn(),
  createNote: vi.fn(async (title) => ({ path: 'planning.md', title })),
  createSubPage: vi.fn(),
  editProperties: vi.fn(async () => 'r2'),
  listNotes: vi.fn(async () => []),
  searchNotes: vi.fn(async () => []),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const TODAY = '2026-12-07'
const event = (path, title, date, fields = {}) => ({
  path,
  title,
  icon: null,
  date,
  end: date,
  time: null,
  endTime: null,
  ...fields,
})
const DATA = {
  events: [
    event('standup.md', 'Standup', '2026-12-08', { time: '09:00', endTime: '09:15' }),
    event('review.md', 'Review', '2026-12-10'),
    event('trip.md', 'Trip', '2026-12-14', { end: '2026-12-16' }),
  ],
  tasks: [
    {
      path: 'todo.md',
      title: 'Todo',
      rev: 'r1',
      line: 3,
      text: 'Pay rent',
      date: '2026-12-09',
      done: false,
    },
  ],
  overdue: [],
}
const task = (path, title, line, text, date) => ({
  path,
  title,
  rev: 'r1',
  line,
  text,
  date,
  done: false,
})
const OVERDUE = [
  task('my bills.md', 'Bills', 2, 'Pay tax', '2026-11-30'),
  task('todo.md', 'Todo', 5, 'Call back', '2026-12-06'),
]
let root, container, onOpen, onChanged, onNews

async function render(props = {}) {
  const view = createElement(CalendarView, {
    version: 1,
    today: TODAY,
    locale: 'en-GB',
    onOpen,
    onChanged,
    onNews,
    ...props,
  })
  await act(async () => root.render(view))
  await settle()
}

// Lets queued writes and loads finish.
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)))
const cell = (key) => container.querySelector(`[data-cell="${key}"]`)
const chip = (path) => container.querySelector(`[data-event="${path}"]`)
const title = () => container.querySelector('h1').textContent
const key = (element, name, options = {}) =>
  act(() =>
    element.dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true, ...options }),
    ),
  )
const click = (element) => act(() => element.click())
const button = (name) =>
  [...container.querySelectorAll('button')].find(
    (element) => (element.getAttribute('aria-label') ?? element.textContent.trim()) === name,
  )
// Types into a React-controlled input.
function type(input, value) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}
// jsdom has no DragEvent, so drags are plain events carrying a fake dataTransfer.
function drag(type, element) {
  const dragEvent = new Event(type, { bubbles: true, cancelable: true })
  dragEvent.dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  act(() => element.dispatchEvent(dragEvent))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onOpen = vi.fn()
  onChanged = vi.fn()
  onNews = vi.fn()
  calendarRange.mockResolvedValue(DATA)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

describe('CalendarView month', () => {
  it('shows six weeks from the locale’s first day, today marked, items on their days', async () => {
    await render()
    expect(calendarRange).toHaveBeenCalledWith('2026-11-30', '2027-01-10', TODAY)
    expect(title()).toBe('December 2026')
    expect(container.querySelector('[role="columnheader"]').getAttribute('aria-label')).toBe(
      'Monday',
    )
    const today = cell(TODAY)
    expect(today.getAttribute('aria-current')).toBe('date')
    expect(today.getAttribute('aria-label')).toMatch(/December 2026, today$/)
    expect(cell('2026-12-10').getAttribute('aria-label')).toMatch(/, 1 event: Review$/)
    expect(cell('2026-12-10').textContent).toContain('Review')
    // One tab stop: only the cursor's day lets Tab reach its items.
    expect(chip('review.md').tabIndex).toBe(-1)
    key(cell(TODAY), 'ArrowRight')
    key(document.activeElement, 'ArrowRight')
    key(document.activeElement, 'ArrowRight')
    expect(chip('review.md').tabIndex).toBe(0)
    expect(cell('2026-12-09').textContent).toContain('Pay rent')
    for (const day of ['2026-12-14', '2026-12-15', '2026-12-16']) {
      expect(cell(day).textContent).toContain('Trip')
    }
    expect(cell('2026-12-17').textContent).not.toContain('Trip')
  })

  it('starts the week on Sunday where the locale does', async () => {
    await render({ locale: 'en-US' })
    expect(calendarRange).toHaveBeenCalledWith('2026-11-29', '2027-01-09', TODAY)
    expect(container.querySelector('[role="columnheader"]').getAttribute('aria-label')).toBe(
      'Sunday',
    )
  })

  it('moves between days with the keyboard, turning the month at its edges', async () => {
    await render()
    expect(document.activeElement).toBe(cell(TODAY))
    key(cell(TODAY), 'ArrowRight')
    expect(document.activeElement).toBe(cell('2026-12-08'))
    key(document.activeElement, 'ArrowDown')
    expect(document.activeElement).toBe(cell('2026-12-15'))
    key(document.activeElement, 'End')
    expect(document.activeElement).toBe(cell('2026-12-20'))
    key(document.activeElement, 'PageDown')
    expect(title()).toBe('January 2027')
    expect(document.activeElement).toBe(cell('2027-01-01'))
    key(document.activeElement, 'ArrowUp')
    expect(document.activeElement).toBe(cell('2026-12-25'))
    expect(document.activeElement.tabIndex).toBe(0)
  })

  it('steps by month from the header and comes back to today', async () => {
    await render()
    click(button('Next month'))
    await settle()
    expect(title()).toBe('January 2027')
    expect(calendarRange).toHaveBeenLastCalledWith('2026-12-28', '2027-02-07', TODAY)
    click(button('Today'))
    expect(title()).toBe('December 2026')
  })

  it('opens an event’s or a task’s page', async () => {
    await render()
    click(chip('review.md'))
    expect(onOpen).toHaveBeenCalledWith({ path: 'review.md', title: 'Review' }, 'body')
    click(cell('2026-12-09').querySelector('[data-chip]'))
    expect(onOpen).toHaveBeenLastCalledWith({ path: 'todo.md', title: 'Todo' }, 'body')
    expect(document.querySelector('[role="dialog"]')).toBeNull()
  })

  it('makes an event page on a clicked day, at the top level', async () => {
    await render()
    click(cell('2026-12-10'))
    const dialog = document.querySelector('[role="dialog"]')
    expect(dialog.getAttribute('aria-label')).toMatch(/^New event on Thursday,? 10 December 2026$/)
    expect(dialog.textContent).toContain('Top level')
    type(dialog.querySelector('input'), 'Planning')
    type(dialog.querySelector('input[aria-label="Starts"]'), '14:00')
    await act(async () => dialog.requestSubmit())
    await settle()
    expect(createNote).toHaveBeenCalledWith('Planning', { date: '2026-12-10', time: '14:00' })
    expect(editProperties).not.toHaveBeenCalled()
    expect(onNews).toHaveBeenCalledWith('Added Planning on Thursday 10 December')
    expect(onChanged).toHaveBeenCalled()
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(document.activeElement).toBe(cell('2026-12-10'))
  })

  it('keeps the dialog open with the reason when the page can’t be made', async () => {
    createNote.mockRejectedValueOnce(
      new Error('The disk is full. Free some space, then try again.'),
    )
    await render()
    click(cell('2026-12-10'))
    const dialog = document.querySelector('[role="dialog"]')
    await act(async () => dialog.requestSubmit())
    await settle()
    expect(dialog.querySelector('[role="alert"]').textContent).toBe(
      'The disk is full. Free some space, then try again.',
    )
    expect(dialog.isConnected).toBe(true)
  })

  it('makes the new-event dialog modal: Tab stays inside, Escape closes to the day', async () => {
    await render()
    click(cell('2026-12-10'))
    const dialog = document.querySelector('[role="dialog"]')
    expect(dialog.getAttribute('aria-modal')).toBe('true')
    const inside = dialog.querySelector('[aria-haspopup="dialog"]')
    const names = inside
      .getAttribute('aria-labelledby')
      .split(' ')
      .map((id) => document.getElementById(id).textContent)
    expect(names).toEqual(['Inside', 'Top level'])
    const titleInput = dialog.querySelector('input')
    expect(document.activeElement).toBe(titleInput)
    key(titleInput, 'Tab', { shiftKey: true })
    expect(document.activeElement).toBe(button('Create'))
    key(button('Create'), 'Tab')
    expect(document.activeElement).toBe(titleInput)
    key(titleInput, 'Escape')
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(document.activeElement).toBe(cell('2026-12-10'))
  })

  it('moves a dragged event to the day it is dropped on', async () => {
    await render()
    drag('dragstart', chip('review.md').parentElement)
    drag('dragover', cell('2026-12-11'))
    drag('drop', cell('2026-12-11'))
    // Shown there before the write lands.
    expect(cell('2026-12-11').textContent).toContain('Review')
    await settle()
    expect(editProperties).toHaveBeenCalledWith('review.md', [
      ['date', '2026-12-11'],
      ['end', null],
    ])
    expect(onNews).toHaveBeenCalledWith('Moved Review to Friday 11 December')
    expect(onChanged).toHaveBeenCalled()
  })

  it('moves a multi-day event by as many days as it was dragged, from any of its days', async () => {
    await render()
    drag('dragstart', cell('2026-12-16').querySelector('[data-event="trip.md"]').parentElement)
    drag('dragover', cell('2026-12-17'))
    drag('drop', cell('2026-12-17'))
    await settle()
    expect(editProperties).toHaveBeenCalledWith('trip.md', [
      ['date', '2026-12-15'],
      ['end', '2026-12-17'],
    ])
  })

  it('moves an event a day with Alt+arrow keys, keeping its length', async () => {
    await render()
    act(() => chip('trip.md').focus())
    key(chip('trip.md'), 'ArrowLeft', { altKey: true })
    await settle()
    expect(editProperties).toHaveBeenCalledWith('trip.md', [
      ['date', '2026-12-13'],
      ['end', '2026-12-15'],
    ])
  })

  it('says why a move failed', async () => {
    editProperties.mockRejectedValueOnce(new Error('This page changed in another app meanwhile.'))
    await render()
    act(() => chip('review.md').focus())
    key(chip('review.md'), 'ArrowRight', { altKey: true })
    await settle()
    expect(container.querySelector('[role="alert"]').textContent).toContain(
      '“Review” wasn’t moved. This page changed in another app meanwhile.',
    )
    click(button('Dismiss'))
    expect(container.querySelector('[role="alert"]')).toBeNull()
  })

  it('offers no changes in a read-only vault', async () => {
    await render({ readOnly: true })
    click(cell('2026-12-10'))
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(chip('review.md').parentElement.getAttribute('draggable')).toBe('false')
  })

  it('says when the calendar can’t load, and tries again', async () => {
    calendarRange.mockRejectedValueOnce(new Error('Disk gone'))
    await render()
    const alert = container.querySelector('[role="alert"]')
    expect(alert.textContent).toContain('Couldn’t load the calendar. Disk gone')
    click(button('Retry'))
    await settle()
    expect(calendarRange).toHaveBeenCalledTimes(2)
    expect(container.querySelector('[role="alert"]')).toBeNull()
  })
})

describe('CalendarView week and agenda', () => {
  it('puts timed events in the hours and the rest in the all-day row', async () => {
    await render()
    click(button('Week'))
    await settle()
    expect(calendarRange).toHaveBeenLastCalledWith('2026-12-07', '2026-12-13', TODAY)
    expect(cell('2026-12-08Tall').textContent).not.toContain('Standup')
    expect(chip('standup.md').closest('[style]').style.top).toBe(`${(540 / 1440) * 100}%`)
    expect(cell('2026-12-10Tall').textContent).toContain('Review')
    expect(chip('trip.md')).toBeNull()
  })

  it('moves through the hours with the keyboard and starts an event at the hour picked', async () => {
    await render()
    click(button('Week'))
    act(() => cell(`${TODAY}T9`).focus())
    key(cell(`${TODAY}T9`), 'ArrowDown')
    expect(document.activeElement).toBe(cell(`${TODAY}T10`))
    key(document.activeElement, 'ArrowRight')
    key(document.activeElement, 'Enter')
    const dialog = document.querySelector('[role="dialog"]')
    expect(dialog.getAttribute('aria-label')).toMatch(/Tuesday,? 8 December/)
    expect(dialog.querySelector('input[aria-label="Starts"]').value).toBe('10:00')
  })

  it('names timed events in their hours’ labels, and Tab reaches them from the hour', async () => {
    await render()
    click(button('Week'))
    await settle()
    expect(cell('2026-12-08T9').getAttribute('aria-label')).toMatch(/, Standup$/)
    expect(cell('2026-12-08T10').getAttribute('aria-label')).not.toContain('Standup')
    expect(chip('standup.md').tabIndex).toBe(-1)
    act(() => cell(`${TODAY}T9`).focus())
    key(cell(`${TODAY}T9`), 'ArrowRight')
    expect(chip('standup.md').tabIndex).toBe(0)
  })

  it('keeps the keyboard on a clicked hour', async () => {
    await render()
    click(button('Week'))
    click(cell(`${TODAY}T14`))
    click(button('Cancel'))
    expect(document.activeElement).toBe(cell(`${TODAY}T14`))
    expect(cell(`${TODAY}T14`).tabIndex).toBe(0)
    expect(cell(`${TODAY}T9`).tabIndex).toBe(-1)
  })

  it('follows an event moved out of the week, and never pulls focus back to it later', async () => {
    await render()
    click(button('Week'))
    await settle()
    act(() => chip('review.md').focus())
    key(chip('review.md'), 'ArrowDown', { altKey: true })
    expect(title()).toMatch(/^14\s*–\s*20 Dec 2026$/)
    expect(document.activeElement).toBe(chip('review.md'))
    await settle()
    // The index still has it on the 10th, so the week before shows it again.
    act(() => button('Previous week').focus())
    click(button('Previous week'))
    await settle()
    expect(document.activeElement).toBe(button('Previous week'))
  })

  it('lists the coming days and ticks a dated task through the vault', async () => {
    setTaskDone.mockResolvedValueOnce('r2')
    await render()
    click(container.querySelector('[role="radio"][aria-label="Agenda"]'))
    await settle()
    expect(calendarRange).toHaveBeenLastCalledWith(TODAY, '2027-01-05', TODAY)
    const headings = [...container.querySelectorAll('h3')].map((heading) => heading.textContent)
    expect(headings[0]).toBe('Tuesday 8 December')
    const box = container.querySelector('input[type="checkbox"]')
    expect(container.querySelector(`label[for="${box.id}"]`).textContent).toBe('Pay rent')
    // The index after the tick.
    calendarRange.mockResolvedValue({
      ...DATA,
      tasks: [{ ...DATA.tasks[0], rev: 'r2', done: true }],
    })
    click(box)
    expect(box.checked).toBe(true)
    await settle()
    expect(setTaskDone).toHaveBeenCalledWith('todo.md', 'r1', 3, true)
    expect(onNews).toHaveBeenCalledWith('Ticked Pay rent')
    expect(onChanged).toHaveBeenCalled()
    expect(container.querySelector('input[type="checkbox"]').checked).toBe(true)
  })

  it('ticks twice in a row from the rev the first tick left', async () => {
    setTaskDone.mockResolvedValueOnce('r2').mockResolvedValueOnce('r3')
    await render()
    click(container.querySelector('[role="radio"][aria-label="Agenda"]'))
    await settle()
    const box = container.querySelector('input[type="checkbox"]')
    // Both before the first write lands.
    click(box)
    click(box)
    await settle()
    expect(setTaskDone.mock.calls).toEqual([
      ['todo.md', 'r1', 3, true],
      ['todo.md', 'r2', 3, false],
    ])
  })

  it('says how to add something when nothing is planned', async () => {
    calendarRange.mockResolvedValue({ events: [], tasks: [], overdue: [] })
    await render()
    click(container.querySelector('[role="radio"][aria-label="Agenda"]'))
    await settle()
    expect(container.textContent).toContain('Nothing planned for these 30 days')
    expect(container.textContent).toContain('- [ ] Pay rent 📅 2026-12-07')
    expect(button('0 overdue')).toBeUndefined()
  })
})

describe('CalendarView overdue tasks', () => {
  const overdueSection = () => container.querySelector('#agenda-overdue')?.closest('section')
  const overdueBox = (text) =>
    [...overdueSection().querySelectorAll('li')]
      .find((row) => row.querySelector('label').textContent === text)
      .querySelector('input')

  beforeEach(() => calendarRange.mockResolvedValue({ ...DATA, overdue: OVERDUE }))

  it('counts them in the header, which opens the Agenda from today led by them', async () => {
    await render()
    click(button('Next month'))
    await settle()
    click(button('2 overdue'))
    await settle()
    expect(title()).toBe('From 7 Dec 2026')
    expect(calendarRange).toHaveBeenLastCalledWith(TODAY, '2027-01-05', TODAY)
    const headings = [...container.querySelectorAll('h3')].map((heading) => heading.textContent)
    expect(headings.slice(0, 2)).toEqual(['Overdue', 'Tuesday 8 December'])
    const labels = [...overdueSection().querySelectorAll('label')].map((label) => label.textContent)
    expect(labels).toEqual(['Pay tax', 'Call back'])
    const due = overdueBox('Pay tax').getAttribute('aria-describedby')
    expect(document.getElementById(due).textContent).toBe('Due 30 Nov 2026')
    click(button('Open Bills'))
    expect(onOpen).toHaveBeenCalledWith({ path: 'my bills.md', title: 'Bills' }, 'body')
  })

  it('keeps a ticked one in sight, to untick from the rev the tick left', async () => {
    setTaskDone.mockResolvedValueOnce('r2').mockResolvedValueOnce('r3')
    await render()
    click(button('2 overdue'))
    await settle()
    // The index after the tick no longer lists it.
    calendarRange.mockResolvedValue({ ...DATA, overdue: [OVERDUE[1]] })
    click(overdueBox('Pay tax'))
    await settle()
    expect(setTaskDone).toHaveBeenLastCalledWith('my bills.md', 'r1', 2, true)
    expect(overdueBox('Pay tax').checked).toBe(true)
    expect(button('1 overdue')).toBeDefined()
    calendarRange.mockResolvedValue({
      ...DATA,
      overdue: [{ ...OVERDUE[0], rev: 'r3' }, OVERDUE[1]],
    })
    click(overdueBox('Pay tax'))
    await settle()
    expect(setTaskDone).toHaveBeenLastCalledWith('my bills.md', 'r2', 2, false)
    expect(overdueBox('Pay tax').checked).toBe(false)
    expect(button('2 overdue')).toBeDefined()
  })

  it('drops a failed tick for the index’s word', async () => {
    setTaskDone.mockRejectedValueOnce(new Error('The page changed'))
    await render()
    click(button('2 overdue'))
    await settle()
    // Edited elsewhere: the task moved down a line, which the tick then failed on.
    calendarRange.mockResolvedValue({ ...DATA, overdue: [{ ...OVERDUE[0], line: 3 }, OVERDUE[1]] })
    click(overdueBox('Pay tax'))
    await settle()
    const rows = [...overdueSection().querySelectorAll('li')].map(
      (row) => `${row.querySelector('label').textContent}:${row.querySelector('input').checked}`,
    )
    expect(rows).toEqual(['Pay tax:false', 'Call back:false'])
    expect(container.textContent).toContain('The page changed')
  })

  it('keeps a tick through a load that started before it', async () => {
    let tickDone, loadDone
    setTaskDone.mockReturnValueOnce(new Promise((resolve) => (tickDone = resolve)))
    await render()
    click(button('2 overdue'))
    await settle()
    calendarRange.mockReturnValueOnce(new Promise((resolve) => (loadDone = resolve)))
    await render({ version: 2 })
    click(overdueBox('Pay tax'))
    // The load read the index before the tick was written.
    await act(async () => loadDone({ ...DATA, overdue: OVERDUE }))
    expect(overdueBox('Pay tax').checked).toBe(true)
    calendarRange.mockResolvedValue({ ...DATA, overdue: [OVERDUE[1]] })
    await act(async () => tickDone('r2'))
    await settle()
    expect(overdueBox('Pay tax').checked).toBe(true)
    expect(button('1 overdue')).toBeDefined()
  })

  it('leaves them out of an Agenda that doesn’t start today', async () => {
    await render()
    click(container.querySelector('[role="radio"][aria-label="Agenda"]'))
    click(button('Next 30 days'))
    await settle()
    expect(overdueSection()).toBeUndefined()
    expect(button('2 overdue')).toBeDefined()
  })

  it('offers no ticks in a read-only vault', async () => {
    await render({ readOnly: true })
    click(button('2 overdue'))
    await settle()
    expect(overdueBox('Pay tax').disabled).toBe(true)
  })
})
