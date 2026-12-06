import { useCallback, useRef, useState } from 'react'
import { isComposing } from '../keys.js'
import { pickCoverImage } from './coverImage.js'
import { IconPicker } from './IconPicker.jsx'

const STATUSES = ['active', 'review', 'backlog', 'done', 'archived']

// Write policies in plain words (docs/01 §2).
const AGENT_ACCESS = [
  ['human_locked', 'Read only'],
  ['review_only', 'Comment only'],
  ['append_only', 'Append to logs'],
  ['hybrid', 'Can edit'],
  ['agent_managed', 'Agent-managed'],
]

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
export function PropertyBar({
  properties,
  fallbackTitle,
  titleRef,
  onChange,
  onSubmitTitle,
  onAddCover,
  coverBusy,
  addCoverRef,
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
  return (
    <div className="group/header mb-6 space-y-3">
      <div className="flex items-end gap-1">
        <PageIcon
          icon={typeof properties.icon === 'string' ? properties.icon.trim() : ''}
          onChange={(icon) => onChange('icon', icon)}
        />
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
      <input
        ref={titleRef}
        value={title}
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
      <dl className="grid grid-cols-[7rem_minmax(0,1fr)] items-center gap-x-3 gap-y-1.5 text-sm">
        {noteType && (
          <Row label="Type">
            <span className="px-2 text-stone-600 dark:text-stone-300">{noteType}</span>
          </Row>
        )}
        <Row label="Status" htmlFor="property-status">
          <Select
            id="property-status"
            value={scalarText(properties.status)}
            options={STATUSES.map((status) => [status, status])}
            onChange={(value) => onChange('status', value || null)}
          />
        </Row>
        <Row label="Tags" htmlFor="property-tags">
          <TagEditor
            id="property-tags"
            tags={tagsOf(properties)}
            onChange={(tags) => onChange('tags', tags.length ? tags : null)}
          />
        </Row>
        <Row label="Agent access" htmlFor="property-agent-access">
          <Select
            id="property-agent-access"
            value={scalarText(properties.write_policy)}
            options={AGENT_ACCESS}
            onChange={(value) => onChange('write_policy', value || null)}
          />
        </Row>
      </dl>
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

function Row({ label, htmlFor, children }) {
  return (
    <>
      <dt className="text-stone-500 dark:text-stone-400">
        {htmlFor ? <label htmlFor={htmlFor}>{label}</label> : label}
      </dt>
      <dd className="min-w-0">{children}</dd>
    </>
  )
}

// Keeps an unknown current value selectable, so opening a note never changes it.
function Select({ id, value, options, onChange }) {
  const known = options.some(([option]) => option === value)
  return (
    <select
      id={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      className={fieldClass}
    >
      <option value="">—</option>
      {!known && value !== '' && <option value={value}>{value}</option>}
      {options.map(([option, label]) => (
        <option key={option} value={option}>
          {label}
        </option>
      ))}
    </select>
  )
}

// Chips with remove buttons; Enter or a comma adds the typed tag.
function TagEditor({ id, tags, onChange }) {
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
    <div className="flex flex-wrap items-center gap-1.5">
      {tags.map((tag, index) => (
        <span
          key={`${index}:${tag}`}
          className="inline-flex items-center gap-1 rounded-md bg-stone-100 py-0.5 pr-1 pl-2 text-stone-700 dark:bg-stone-800 dark:text-stone-200"
        >
          {tag}
          <button
            type="button"
            aria-label={`Remove tag ${tag}`}
            onClick={() => remove(index)}
            className="rounded px-1 text-stone-500 transition-colors duration-[120ms] hover:bg-stone-200 hover:text-stone-800 dark:hover:bg-stone-700 dark:hover:text-stone-100"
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
        placeholder={tags.length ? 'Add tag' : 'Add tags'}
        className={`${fieldClass} min-w-24 flex-1`}
      />
    </div>
  )
}

const fieldClass =
  'rounded-md border border-transparent bg-transparent px-2 py-1 outline-none transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:border-indigo-300 focus-visible:bg-white dark:hover:bg-stone-800 dark:focus-visible:border-indigo-700 dark:focus-visible:bg-stone-900'
