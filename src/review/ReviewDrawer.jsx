import { useEffect, useRef, useState } from 'react'
import { DiffHunks } from '../panels/DiffHunks.jsx'
import { useCompact } from '../ui/compact.js'
import { isComposing } from '../ui/keys.js'
import { trapTab } from '../ui/trapTab.js'
import { errorMessage } from '../vault/vault.js'
import { REVIEW_KINDS, cardKind } from './cards.js'

const SUGGESTION_LABELS = { removed: 'Replace: ', added: 'With: ', same: '' }

// An agent's review comments on the open page (docs/03 §4 item 1): a drawer at the right
// on desktop listing every card, a bottom sheet with one card at a time on a phone.
// - `cards`: open comments in page order, from `orderCards`; `active`, the id of the one shown.
// - `onShow(id)`: shows another card; Alt+↓/↑ and the sheet's arrows step through them.
// - `onAccept(id)`, `onDismiss(id)`, `onReply(id, text)`: resolve once written; reject with a
//   vault error, shown on the card.
// - `onClose()`: closes the drawer; the parent puts focus back in the text.
// - `readOnly`: cards show, without the buttons that change the page.
export function ReviewDrawer({
  cards,
  active,
  onShow,
  onAccept,
  onDismiss,
  onReply,
  onClose,
  readOnly,
}) {
  const compact = useCompact()
  const dialog = useRef(null)
  // `{ id, action }` while a change is written; `{ id, message }` after one failed.
  const [busy, setBusy] = useState(null)
  const [failed, setFailed] = useState(null)
  const [drafts, setDrafts] = useState({})
  const index = Math.max(
    0,
    cards.findIndex((card) => card.id === active),
  )

  // Each card shown takes the keyboard, so its buttons are a Tab away.
  useEffect(() => {
    const card = dialog.current?.querySelector(`[data-review-card="${active}"]`)
    card?.focus({ preventScroll: true })
    card?.scrollIntoView?.({ block: 'nearest' })
  }, [active])

  const step = (direction) => {
    const next = cards[(index + direction + cards.length) % cards.length]
    if (next) onShow(next.id)
  }

  const run = async (id, action, write) => {
    if (busy) return
    setBusy({ id, action })
    setFailed(null)
    // Keys keep reaching the drawer while the focused button is busy or goes.
    dialog.current?.focus({ preventScroll: true })
    try {
      await write()
      return true
    } catch (error) {
      setFailed({ id, message: errorMessage(error) })
      return false
    } finally {
      setBusy(null)
    }
  }

  const reply = async (event, id) => {
    event.preventDefault()
    const text = (drafts[id] ?? '').trim()
    if (!text) return
    if (await run(id, 'reply', () => onReply(id, text))) {
      setDrafts((current) => ({ ...current, [id]: '' }))
    }
  }

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    if (event.key === 'Escape') {
      event.preventDefault()
      onClose()
    } else if (event.key === 'Tab') {
      trapTab(event, dialog.current)
    } else if (event.altKey && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      event.preventDefault()
      step(event.key === 'ArrowDown' ? 1 : -1)
    }
  }

  const shown = compact ? [cards[index]] : cards
  const panel = (
    <div
      ref={dialog}
      role="dialog"
      aria-modal={compact || undefined}
      aria-labelledby="review-heading"
      tabIndex={-1}
      onKeyDown={onKeyDown}
      className={`flex flex-col bg-white outline-none dark:bg-stone-900 ${
        compact
          ? 'sheet-up-enter max-h-[80vh] w-full rounded-t-2xl border-t border-stone-200 pb-[env(safe-area-inset-bottom)] shadow-2xl shadow-stone-900/20 dark:border-stone-700 dark:shadow-black/50'
          : 'sheet-enter fixed top-11 right-0 bottom-0 z-20 w-80 border-l border-stone-200 dark:border-stone-700'
      }`}
    >
      <header className="flex items-center gap-2 border-b border-stone-200 px-4 py-2 dark:border-stone-700">
        <h2 id="review-heading" className="min-w-0 flex-1 text-sm font-semibold">
          Agent review
          <span className="ml-2 font-normal text-stone-500 dark:text-stone-400">
            {index + 1} of {cards.length}
          </span>
        </h2>
        {cards.length > 1 && (
          <>
            <button
              type="button"
              onClick={() => step(-1)}
              aria-label="Previous comment"
              title="Previous comment (Alt+↑)"
              className={iconButton}
            >
              <span aria-hidden="true">↑</span>
            </button>
            <button
              type="button"
              onClick={() => step(1)}
              aria-label="Next comment"
              title="Next comment (Alt+↓)"
              className={iconButton}
            >
              <span aria-hidden="true">↓</span>
            </button>
          </>
        )}
        <button type="button" onClick={onClose} aria-label="Close review" className={iconButton}>
          <span aria-hidden="true">×</span>
        </button>
      </header>
      <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3">
        {shown.map((card) => (
          <ReviewCard
            key={card.id}
            card={card}
            active={card.id === cards[index].id}
            onPick={() => onShow(card.id)}
            busy={busy?.id === card.id ? busy.action : null}
            error={failed?.id === card.id ? failed.message : null}
            draft={drafts[card.id] ?? ''}
            onDraft={(text) => setDrafts((current) => ({ ...current, [card.id]: text }))}
            onAccept={() => run(card.id, 'accept', () => onAccept(card.id))}
            onDismiss={() => run(card.id, 'dismiss', () => onDismiss(card.id))}
            onReply={(event) => reply(event, card.id)}
            readOnly={readOnly}
          />
        ))}
      </div>
    </div>
  )

  if (!compact) return panel
  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        event.preventDefault()
        onClose()
      }}
    >
      {panel}
    </div>
  )
}

function ReviewCard({
  card,
  active,
  onPick,
  busy,
  error,
  draft,
  onDraft,
  onAccept,
  onDismiss,
  onReply,
  readOnly,
}) {
  const kind = REVIEW_KINDS[cardKind(card)]
  const titleId = `review-${card.id}-title`
  return (
    <section
      data-review-card={card.id}
      tabIndex={-1}
      aria-labelledby={titleId}
      aria-current={active || undefined}
      onFocus={(event) => {
        if (!active && event.target === event.currentTarget) onPick()
      }}
      onMouseDown={() => {
        if (!active) onPick()
      }}
      className={`rounded-lg border p-3 text-sm outline-none transition-colors duration-[120ms] focus-visible:ring-2 focus-visible:ring-indigo-400 ${
        active
          ? 'border-indigo-300 bg-indigo-50/40 dark:border-indigo-700 dark:bg-indigo-950/30'
          : 'border-stone-200 dark:border-stone-700'
      }`}
    >
      <h3 id={titleId} className="flex items-baseline gap-1.5 font-medium">
        <span aria-hidden="true">{kind.icon}</span>
        <span>{kind.label}</span>
        <span className="min-w-0 truncate font-normal text-stone-500 dark:text-stone-400">
          on {card.title}
        </span>
      </h3>
      <p className="mt-1.5 whitespace-pre-wrap text-stone-800 dark:text-stone-100">
        {card.comment}
      </p>
      {card.suggestion && (
        <div className="mt-2">
          <DiffHunks
            hunks={[
              [
                { kind: 'removed', text: card.suggestion.old },
                { kind: 'added', text: card.suggestion.new },
              ],
            ]}
            labels={SUGGESTION_LABELS}
          />
        </div>
      )}
      {card.replies.length > 0 && (
        <ul aria-label="Your replies" className="mt-2 space-y-1">
          {card.replies.map((text, index) => (
            <li key={index} className="whitespace-pre-wrap text-stone-600 dark:text-stone-300">
              <span className="font-medium">You:</span> {text}
            </li>
          ))}
        </ul>
      )}
      {!readOnly && (
        <>
          <div className="mt-3 flex flex-wrap gap-2">
            {card.suggestion && (
              <button
                type="button"
                onClick={onAccept}
                aria-disabled={busy !== null || undefined}
                className={`${cardButton} bg-indigo-600 font-medium text-white hover:bg-indigo-700 dark:bg-indigo-500`}
              >
                {busy === 'accept' ? 'Accepting…' : 'Accept Change'}
              </button>
            )}
            <button
              type="button"
              onClick={onDismiss}
              aria-disabled={busy !== null || undefined}
              className={`${cardButton} text-stone-700 hover:bg-stone-100 dark:text-stone-200 dark:hover:bg-stone-800`}
            >
              {busy === 'dismiss' ? 'Dismissing…' : 'Dismiss'}
            </button>
          </div>
          <form onSubmit={onReply} className="mt-2 flex gap-2">
            <input
              value={draft}
              onChange={(event) => onDraft(event.target.value)}
              aria-label={`Reply to the comment on ${card.title}`}
              placeholder="Reply to the agent…"
              className="min-h-9 min-w-0 flex-1 rounded-md border border-stone-200 bg-white px-2 text-sm outline-none transition-colors duration-[120ms] placeholder:text-stone-400 focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-950 dark:focus-visible:ring-indigo-900"
            />
            <button
              type="submit"
              aria-disabled={busy !== null || !draft.trim() || undefined}
              className={`${cardButton} text-stone-700 hover:bg-stone-100 aria-disabled:opacity-50 dark:text-stone-200 dark:hover:bg-stone-800`}
            >
              {busy === 'reply' ? 'Sending…' : 'Reply'}
            </button>
          </form>
        </>
      )}
      <p role="alert" className="pt-1 text-sm text-red-700 empty:hidden dark:text-red-300">
        {error ? `Couldn’t change the page. ${error}` : ''}
      </p>
    </section>
  )
}

const iconButton =
  'shrink-0 rounded-md px-2 py-0.5 text-base leading-none text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800'

const cardButton =
  'min-h-9 rounded-md px-3 text-sm transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 aria-disabled:cursor-wait'
