import {
  eventWhen,
  eventsOn,
  formatDay,
  formatTime,
  isMultiDay,
  tasksOn,
} from '../calendarDates.js'

// The days ahead that hold events or dated tasks, one list each; tasks tick from here.
export function CalendarAgenda({ cal, days, loading }) {
  if (loading) {
    return (
      <ul aria-hidden="true" className="space-y-3 px-6 pt-4">
        {[60, 40, 70].map((width) => (
          <li
            key={width}
            className="h-4 rounded bg-stone-200 dark:bg-stone-800"
            style={{ width: `${width}%` }}
          />
        ))}
      </ul>
    )
  }
  const filled = days
    .map((day) => ({ day, events: eventsOn(cal.events, day), tasks: tasksOn(cal.tasks, day) }))
    .filter(({ events, tasks }) => events.length || tasks.length)
  if (!filled.length) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 px-6 py-16 text-center">
        <p className="font-medium">Nothing planned for these {days.length} days</p>
        <p className="max-w-md text-sm text-stone-500 dark:text-stone-400">
          Click a day in Month or Week to add an event, or end a to-do with 📅 and a date, like{' '}
          <code className="rounded bg-stone-100 px-1 dark:bg-stone-800">
            - [ ] Pay rent 📅 {days[0]}
          </code>
          .
        </p>
      </div>
    )
  }
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-8">
      {filled.map(({ day, events, tasks }) => (
        <section
          key={day}
          aria-labelledby={`agenda-${day}`}
          className="border-b border-stone-100 py-3 last:border-b-0 dark:border-stone-800"
        >
          <h3 id={`agenda-${day}`} className="mb-1.5 flex items-center gap-2 text-sm font-semibold">
            {formatDay(day, cal.locale, { weekday: 'long', day: 'numeric', month: 'long' })}
            {day === cal.today && (
              <span className="rounded-full bg-indigo-100 px-2 text-xs font-medium text-indigo-900 dark:bg-indigo-900 dark:text-indigo-100">
                Today
              </span>
            )}
          </h3>
          <ul className="space-y-0.5">
            {events.map((event) => (
              <li key={`event:${event.path}`}>
                <button
                  type="button"
                  onClick={() => cal.open(event)}
                  aria-label={`${event.title}, ${eventWhen(event, cal.locale)}`}
                  className={agendaRow}
                >
                  <span className="w-20 shrink-0 text-stone-500 dark:text-stone-400">
                    {event.time && !isMultiDay(event)
                      ? formatTime(event.time, cal.locale)
                      : 'All day'}
                  </span>
                  <span className="min-w-0 truncate">
                    {event.icon && (
                      <span aria-hidden="true" className="mr-1.5">
                        {event.icon}
                      </span>
                    )}
                    {event.title}
                  </span>
                </button>
              </li>
            ))}
            {tasks.map((task) => (
              <li
                key={`task:${task.path}:${task.line}`}
                className="flex items-center gap-2 px-2 py-1"
              >
                <input
                  type="checkbox"
                  id={`task-${task.path}-${task.line}`}
                  checked={task.done}
                  disabled={cal.readOnly}
                  onChange={() => cal.tick(task, !task.done)}
                  className="size-4 shrink-0 accent-indigo-600"
                />
                <label
                  htmlFor={`task-${task.path}-${task.line}`}
                  className={`min-w-0 flex-1 truncate text-sm ${task.done ? 'text-stone-500 line-through dark:text-stone-400' : ''}`}
                >
                  {task.text}
                </label>
                <button
                  type="button"
                  onClick={() => cal.open(task)}
                  aria-label={`Open ${task.title}`}
                  className="max-w-[40%] shrink-0 truncate rounded px-1.5 text-xs text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800"
                >
                  {task.title}
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  )
}

const agendaRow =
  'flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800'
