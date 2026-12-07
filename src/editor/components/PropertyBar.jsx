import { useCallback, useRef, useState } from 'react'
import { formatDay, formatTime, isDay, isTime } from '../../calendar/calendarDates.js'
import { isComposing } from '../../ui/keys.js'
import { pickCoverImage } from './coverImage.js'
import { IconPicker } from './IconPicker.jsx'
import { PropertyMenu } from './PropertyMenu.jsx'

export const STATUSES = [
  { value: 'active', label: 'Active' },
  { value: 'review', label: 'Review' },
  { value: 'backlog', label: 'Backlog' },
  { value: 'done', label: 'Done' },
  { value: 'archived', label: 'Archived' },
]

const STATUS_TONES = {
  active: 'bg-sky-100 text-sky-800 dark:bg-sky-900/50 dark:text-sky-200',
  review: 'bg-amber-100 text-amber-900 dark:bg-amber-900/40 dark:text-amber-200',
  backlog: 'bg-stone-200/70 text-stone-700 dark:bg-stone-700/60 dark:text-stone-200',
  done: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-200',
  archived: 'bg-stone-100 text-stone-500 dark:bg-stone-800 dark:text-stone-400',
}

// Write policies in plain words, with what each lets agents do (docs/01 §2).
export const AGENT_ACCESS = [
  {
    value: 'human_locked',
    label: 'Read only',
    hint: 'Agents can read this note but never change it.',
  },
  {
    value: 'review_only',
    label: 'Comment only',
    hint: 'Agents leave comments and suggestions in the margin.',
  },
  {
    value: 'append_only',
    label: 'Append to logs',
    hint: 'Agents add entries under Session Log or Decisions.',
  },
  { value: 'hybrid', label: 'Can edit', hint: 'Agents can edit sections and move the note.' },
  {
    value: 'agent_managed',
    label: 'Agent-managed',
    hint: 'Agents keep this note up to date themselves.',
  },
]

// Properties a page shows only once it has them or they are added from its ⋯ menu.
// - `input`: the event dates (docs/01 §7), edited in the platform's own picker.
// - `requires`: offered only once the page has a value for that key.
export const OPTIONAL_PROPERTIES = [
  { key: 'status', label: 'Status' },
  { key: 'tags', label: 'Tags' },
  { key: 'write_policy', label: 'Agent access' },
  { key: 'date', label: 'Date', input: 'date' },
  { key: 'end', label: 'End date', input: 'date', requires: 'date' },
  { key: 'time', label: 'Time', input: 'time', requires: 'date' },
  { key: 'end_time', label: 'End time', input: 'time', requires: 'time' },
]

const DATE_PROPERTIES = OPTIONAL_PROPERTIES.filter((property) => property.input)

// The values docs/01 §7 reads; any other is ignored by the Calendar.
const FITS = { date: isDay, time: isTime }

// Whether the page has a value for `key`.
export function hasProperty(properties, key) {
  if (key === 'tags') return tagsOf(properties).length > 0
  return scalarText(properties?.[key]) !== ''
}

// Keys of the optional properties `properties` has values for.
export function presentProperties(properties) {
  if (!properties) return []
  return OPTIONAL_PROPERTIES.map(({ key }) => key).filter((key) => hasProperty(properties, key))
}

// The optional properties a page could add, given the keys it shows; none if its
// frontmatter can't be read.
export function missingProperties(properties, shown) {
  if (properties === null) return []
  return OPTIONAL_PROPERTIES.filter(
    ({ key, requires }) => !shown.includes(key) && (!requires || hasProperty(properties, requires)),
  )
}

// A missing or non-list `tags` value reads as no tags.
export function tagsOf(properties) {
  const tags = properties?.tags
  if (Array.isArray(tags)) return tags.filter(isScalar).map(String)
  return typeof tags === 'string' && tags ? [tags] : []
}

// Text for a plain YAML value; lists and maps are left to the Markdown source.
function scalarText(value) {
  return isScalar(value) ? String(value) : ''
}

function isScalar(value) {
  return ['string', 'number', 'boolean'].includes(typeof value)
}

// Title plus the frontmatter keys people change by hand; the rest stay in the source.
// `fallbackTitle` is the title the note shows without a `title` key.
// `titleRef` receives the title input.
// `onAddCover(file)` stores a picked image as the cover; `coverBusy` while it does.
// `addCoverRef` receives the Add cover button.
// `shown`: keys of OPTIONAL_PROPERTIES to show.
// `readOnly`: values show as text, with nothing to add, remove or change.
export function PropertyBar({
  properties,
  shown = [],
  fallbackTitle,
  titleRef,
  onChange,
  onSubmitTitle,
  onAddCover,
  coverBusy,
  addCoverRef,
  readOnly = false,
}) {
  if (properties === null) {
    return (
      <div className="mb-6">
        <h1 className="text-3xl font-semibold tracking-tight">{fallbackTitle}</h1>
        <p
          role="status"
          className="mt-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
        >
          <span aria-hidden="true">⚠ </span>
          This note’s properties can’t be edited here because its frontmatter can’t be read. Fix it
          in the Markdown file to edit them here.
        </p>
      </div>
    )
  }
  const title = typeof properties.title === 'string' ? properties.title : ''
  const noteType = scalarText(properties.type)
  const icon = typeof properties.icon === 'string' ? properties.icon.trim() : ''
  return (
    <div className="group/header mb-6 space-y-3">
      {readOnly ? (
        icon && <span className="-ml-1 block px-1 text-5xl leading-tight">{icon}</span>
      ) : (
        <div className="flex items-end gap-1">
          <PageIcon icon={icon} onChange={(next) => onChange('icon', next)} />
          {properties.cover == null && (
            <button
              ref={addCoverRef}
              type="button"
              disabled={coverBusy || !onAddCover}
              aria-busy={coverBusy}
              onClick={() => pickCoverImage(onAddCover)}
              className={quietHeaderButton}
            >
              <span aria-hidden="true">▭ </span>
              {coverBusy ? 'Adding cover…' : 'Add cover'}
            </button>
          )}
        </div>
      )}
      {/* Read-only, still selectable for copying. */}
      <input
        ref={titleRef}
        readOnly={readOnly}
        value={readOnly ? title || fallbackTitle : title}
        onChange={(event) => onChange('title', event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !isComposing(event)) {
            event.preventDefault()
            onSubmitTitle()
          }
        }}
        placeholder={fallbackTitle || 'Untitled'}
        aria-label="Title"
        className="note-title w-full rounded-md bg-transparent text-3xl font-semibold tracking-tight outline-none placeholder:text-stone-300 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:placeholder:text-stone-600 dark:focus-visible:ring-indigo-900"
      />
      {(noteType || shown.length > 0) && (
        <dl className="grid grid-cols-[9rem_minmax(0,1fr)] items-start gap-x-1 gap-y-0.5 text-sm">
          {noteType && (
            <Row icon="type" label="Type">
              <span className="flex min-h-7 items-center px-2 text-stone-700 dark:text-stone-300">
                {noteType}
              </span>
            </Row>
          )}
          {shown.includes('status') && (
            <Row icon="status" label="Status" id="property-status">
              <PropertyMenu
                labelledBy="property-status"
                value={scalarText(properties.status)}
                options={STATUSES}
                renderValue={(option) => <StatusChip option={option} />}
                onChange={(value) => onChange('status', value || null)}
                readOnly={readOnly}
              />
            </Row>
          )}
          {shown.includes('tags') && (
            <Row
              icon="tags"
              label="Tags"
              id="property-tags"
              htmlFor={readOnly ? undefined : 'property-tags-input'}
            >
              {readOnly ? (
                <TagList tags={tagsOf(properties)} />
              ) : (
                <TagEditor
                  id="property-tags-input"
                  tags={tagsOf(properties)}
                  onChange={(tags) => onChange('tags', tags.length ? tags : null)}
                />
              )}
            </Row>
          )}
          {shown.includes('write_policy') && (
            <Row icon="agent" label="Agent access" id="property-agent-access">
              <PropertyMenu
                labelledBy="property-agent-access"
                value={scalarText(properties.write_policy)}
                options={AGENT_ACCESS}
                renderValue={(option) => (
                  <span className="text-stone-800 dark:text-stone-200">{option.label}</span>
                )}
                onChange={(value) => onChange('write_policy', value || null)}
                readOnly={readOnly}
              />
            </Row>
          )}
          {DATE_PROPERTIES.filter(({ key }) => shown.includes(key)).map(({ key, label, input }) => (
            <Row
              key={key}
              icon={input}
              label={label}
              id={`property-${key}`}
              htmlFor={readOnly ? undefined : `property-${key}-input`}
            >
              <DateTimeField
                id={`property-${key}-input`}
                type={input}
                value={scalarText(properties[key])}
                min={dateMinimum(properties, key)}
                onChange={(value) => onChange(key, value || null)}
                readOnly={readOnly}
              />
            </Row>
          ))}
        </dl>
      )}
    </div>
  )
}

// The page icon above the title, or a quiet "Add icon" that shows on hover or focus.
function PageIcon({ icon, onChange }) {
  // The button while the picker is open, else null.
  const [trigger, setTrigger] = useState(null)
  const close = useCallback(() => setTrigger(null), [])
  const pick = (next) => {
    trigger.focus()
    setTrigger(null)
    onChange(next)
  }
  return (
    <>
      <button
        type="button"
        aria-label={icon ? 'Change icon' : 'Add icon'}
        aria-haspopup="dialog"
        aria-expanded={trigger !== null}
        onClick={(event) => setTrigger(trigger ? null : event.currentTarget)}
        className={
          icon
            ? '-ml-1 block rounded-lg px-1 text-5xl leading-tight transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800'
            : `-ml-2 ${quietHeaderButton}`
        }
      >
        {icon || (
          <>
            <span aria-hidden="true">☺ </span>Add icon
          </>
        )}
      </button>
      {trigger && (
        <IconPicker trigger={trigger} icon={icon || null} onPick={pick} onClose={close} />
      )}
    </>
  )
}

// Add icon and Add cover: hidden until the header is hovered or the button has focus.
const quietHeaderButton =
  'block rounded-md px-2 py-0.5 text-sm text-stone-500 opacity-0 transition-[opacity,background-color] duration-[120ms] group-hover/header:opacity-100 hover:bg-stone-100 focus-visible:opacity-100 focus-visible:outline-2 focus-visible:outline-indigo-400 aria-busy:opacity-100 aria-expanded:opacity-100 dark:text-stone-400 dark:hover:bg-stone-800'

// The control to focus once a property is added, by key.
export const PROPERTY_FIELDS = {
  status: 'button[aria-labelledby="property-status"]',
  tags: '#property-tags-input',
  write_policy: 'button[aria-labelledby="property-agent-access"]',
  ...Object.fromEntries(DATE_PROPERTIES.map(({ key }) => [key, `#property-${key}-input`])),
}

// The earliest value `key` may hold for the Calendar to keep it: an end date not before the
// start, a one-day event's end time after its start time.
function dateMinimum(properties, key) {
  const fitting = (name, type) => {
    const value = scalarText(properties[name])
    return FITS[type](value) ? value : undefined
  }
  const date = fitting('date', 'date')
  if (key === 'end') return date
  const end = fitting('end', 'date')
  if (key === 'end_time' && !(date && end > date)) return fitting('time', 'time')
  return undefined
}

// A date (`YYYY-MM-DD`) or time (`HH:MM`) in the platform's own picker; emptied, it gives ''.
// A value the Calendar ignores is named beside it once the field is left (a year typed digit
// by digit passes through early ones): one that isn't a real date or time (the picker then
// shows empty, and a pick replaces it), or one before `min` (or at it, for an end time).
export function DateTimeField({ id, type, value, min, onChange, readOnly }) {
  const [editing, setEditing] = useState(false)
  const fits = FITS[type](value)
  if (readOnly) {
    return (
      <span className="flex min-h-7 items-center px-2 py-1">
        {fits ? (
          formatDateTime(type, value)
        ) : (
          <span className={value ? '' : 'text-stone-400 dark:text-stone-500'}>
            {value || 'Empty'}
          </span>
        )}
      </span>
    )
  }
  const early = min && value && (type === 'time' ? value <= min : value < min)
  const problem =
    editing || !value
      ? ''
      : !fits
        ? `“${value}” isn’t a ${type}, so the Calendar skips it.`
        : early
          ? `${type === 'time' ? 'Not after' : 'Before'} the start, so the Calendar skips it.`
          : ''
  return (
    <span className="flex min-h-7 flex-wrap items-center gap-x-2">
      <input
        id={id}
        type={type}
        value={fits ? value : ''}
        min={min}
        // Years past 9999 aren't `YYYY-MM-DD`.
        max={type === 'date' ? '9999-12-31' : undefined}
        aria-invalid={Boolean(problem) || undefined}
        aria-describedby={problem ? `${id}-problem` : undefined}
        onChange={(event) => onChange(event.target.value)}
        onFocus={() => setEditing(true)}
        onBlur={() => setEditing(false)}
        className="min-h-7 rounded-md bg-transparent px-2 py-1 text-stone-800 outline-none transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:bg-stone-100 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:text-stone-200 dark:hover:bg-stone-800 dark:focus-visible:bg-stone-800 dark:focus-visible:ring-indigo-900"
      />
      {problem && (
        <span id={`${id}-problem`} className="text-xs text-amber-800 dark:text-amber-300">
          {problem}
        </span>
      )}
    </span>
  )
}

function formatDateTime(type, value) {
  const locale = navigator.language
  return type === 'date'
    ? formatDay(value, locale, { dateStyle: 'medium' })
    : formatTime(value, locale)
}

// A property's icon and name, then its value. `id` names the label for the value's control;
// `htmlFor` ties the label to a text field instead.
function Row({ icon, label, id, htmlFor, children }) {
  const Label = htmlFor ? 'label' : 'span'
  return (
    <>
      <dt className="flex min-h-7 items-center gap-2 px-1 text-stone-500 dark:text-stone-400">
        <PropertyIcon name={icon} />
        <Label id={id} htmlFor={htmlFor}>
          {label}
        </Label>
      </dt>
      <dd className="min-w-0">{children}</dd>
    </>
  )
}

// Status as a tinted chip; the word is always there, so the tint never carries it alone.
export function StatusChip({ option }) {
  const tone = STATUS_TONES[option.value] ?? STATUS_TONES.backlog
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-md px-1.5 py-px text-[0.8125rem] ${tone}`}
    >
      <span aria-hidden="true" className="size-1.5 rounded-full bg-current opacity-80" />
      {option.label}
    </span>
  )
}

// Line icons for the property names, drawn in the label's colour.
function PropertyIcon({ name }) {
  const paths = {
    type: <path d="M3 5.5 8 3l5 2.5L8 8 3 5.5ZM3 8.5 8 11l5-2.5M3 11.5 8 14l5-2.5" />,
    status: <circle cx="8" cy="8" r="5.25" strokeDasharray="2.6 2" />,
    tags: (
      <>
        <path d="M2.75 8.6V3.5a.75.75 0 0 1 .75-.75h5.1l4.65 4.65a1 1 0 0 1 0 1.4l-3.7 3.7a1 1 0 0 1-1.4 0L2.75 8.6Z" />
        <circle cx="5.75" cy="5.75" r=".9" />
      </>
    ),
    agent: (
      <>
        <rect x="3" y="5" width="10" height="7.5" rx="2" />
        <path d="M8 5V2.75M6 8.5h.01M10 8.5h.01M6.5 10.75h3" />
      </>
    ),
    date: (
      <>
        <rect x="2.75" y="3.5" width="10.5" height="9.75" rx="1.75" />
        <path d="M2.75 6.75h10.5M5.5 2.25v2.5M10.5 2.25v2.5" />
      </>
    ),
    time: (
      <>
        <circle cx="8" cy="8" r="5.25" />
        <path d="M8 5.25V8l1.75 1.25" />
      </>
    ),
  }
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      strokeLinejoin="round"
      className="size-4 shrink-0"
    >
      {paths[name]}
    </svg>
  )
}

const tagChip =
  'inline-flex items-center rounded-md bg-stone-200/70 py-px pl-1.5 text-[0.8125rem] text-stone-700 dark:bg-stone-700/60 dark:text-stone-200'

// The tags as plain chips, for a read-only note.
function TagList({ tags }) {
  return (
    <div className="flex min-h-7 flex-wrap items-center gap-1 px-2 py-1">
      {tags.length ? (
        tags.map((tag, index) => (
          <span key={`${index}:${tag}`} className={`${tagChip} pr-1.5`}>
            {tag}
          </span>
        ))
      ) : (
        <span className="text-stone-400 dark:text-stone-500">Empty</span>
      )}
    </div>
  )
}

// Chips with remove buttons; Enter or a comma adds the typed tag.
export function TagEditor({ id, tags, onChange }) {
  const [draft, setDraft] = useState('')
  const input = useRef(null)
  const add = () => {
    const tag = draft.trim()
    setDraft('')
    if (tag && !tags.includes(tag)) onChange([...tags, tag])
  }
  const remove = (index) => {
    onChange(tags.filter((_, other) => other !== index))
    // The focused chip is gone, so keep the keyboard in the tag field.
    input.current.focus()
  }
  return (
    // The whole row is the field: clicking its empty part goes to the text box.
    <div
      onClick={(event) => event.target === event.currentTarget && input.current.focus()}
      className="flex min-h-7 cursor-text flex-wrap items-center gap-1 rounded-md px-2 py-1 transition-colors duration-[120ms] focus-within:bg-stone-100 hover:bg-stone-100 dark:focus-within:bg-stone-800 dark:hover:bg-stone-800"
    >
      {tags.map((tag, index) => (
        <span key={`${index}:${tag}`} className={`${tagChip} pr-0.5`}>
          {tag}
          <button
            type="button"
            aria-label={`Remove tag ${tag}`}
            onClick={() => remove(index)}
            className="ml-0.5 rounded px-1 text-stone-500 transition-colors duration-[120ms] hover:bg-stone-300/70 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-600 dark:hover:text-stone-100"
          >
            ×
          </button>
        </span>
      ))}
      <input
        ref={input}
        id={id}
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        onKeyDown={(event) => {
          if (isComposing(event)) return
          if (event.key === 'Enter' || event.key === ',') {
            event.preventDefault()
            add()
          } else if (event.key === 'Backspace' && !draft && tags.length) {
            onChange(tags.slice(0, -1))
          }
        }}
        onBlur={add}
        placeholder={tags.length ? 'Add tag' : 'Empty'}
        className="min-w-20 flex-1 bg-transparent outline-none placeholder:text-stone-400 dark:placeholder:text-stone-500"
      />
    </div>
  )
}
