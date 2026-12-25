import { useEffect, useId, useRef, useState } from 'react'
import { IS_APPLE, isComposing } from '../ui/keys.js'
import { useEscapeKey } from '../ui/useEscapeKey.js'
import { useStableCallback } from '../ui/useStableCallback.js'
import { LinkDialog } from './LinkDialog.jsx'
import { problemText } from './problems.js'
import { INPUT, MUTED, PRIMARY_BUTTON, QUIET_BUTTON } from './styles.js'
import { withinTime } from './withinTime.js'

// A comment's opening words, telling one Delete from another.
const EXCERPT_CHARS = 60
function excerptOf(text) {
  const words = [...text.trim().replace(/\s+/g, ' ')]
  return words.length > EXCERPT_CHARS
    ? `${words.slice(0, EXCERPT_CHARS).join('').trimEnd()}…`
    : words.join('')
}

// What the delete being asked about does, the thread judged as it is now.
function deleteEffect({ thread, comment }, threads) {
  const { comments } = threads.find((each) => each.id === thread.id) ?? thread
  const effect =
    comments.length === 1
      ? 'is the only comment, so the thread goes too.'
      : 'is removed for everyone who sees this page.'
  return `“${excerptOf(comment.text)}” ${effect} This can’t be undone.`
}

// The page's comment threads beside it (a bottom sheet on a phone): each thread's passage and
// comments, replies, and for write links Resolve. A passage chosen on the page starts a new
// thread at the top (`draft`, `{ anchor, from }`). It takes the focus on open; Esc closes it.
// - `onSend(operation)`: resolves once the server took it; a rejection is shown here.
// - `ownComments`: ids of the comments the server says this browser may delete. It checks
//   again on each delete.
// - `drafts`: a Map kept by the caller, so typed text outlives the panel closing.
export function CommentsPanel({
  threads,
  drafts,
  shown,
  draft,
  canComment,
  canResolve,
  ownComments,
  askName,
  onSend,
  onCancelDraft,
  onClose,
}) {
  const panel = useRef(null)
  const heading = useRef(null)
  // The delete being asked about: `{ thread, comment, opener }`.
  const [deleting, setDeleting] = useState(null)
  // The one asked about last, once its dialog closed.
  const [asked, setAsked] = useState(null)
  const [announced, setAnnounced] = useState('')
  useEscapeKey(
    useStableCallback(() => {
      // The dialog takes Esc itself, except while its delete runs.
      if (!deleting) onClose()
    }),
  )

  // Focus moves in unless something inside, a new thread's field, already took it.
  useEffect(() => {
    if (!panel.current.contains(document.activeElement)) heading.current.focus()
  }, [])

  useEffect(() => {
    if (!shown) return
    panel.current
      ?.querySelector(`[data-thread="${CSS.escape(shown)}"]`)
      ?.scrollIntoView({ block: 'nearest' })
  }, [shown])

  // The dialog gives the focus back to Delete. With that gone, it goes to the thread, else
  // to the heading: never to another Delete.
  useEffect(() => {
    if (!asked || asked.opener.isConnected) return
    const thread = panel.current.querySelector(`[data-thread="${CSS.escape(asked.thread.id)}"]`)
    const next = thread ?? heading.current
    next.focus()
  }, [asked])

  return (
    <>
      <aside
        ref={panel}
        aria-label="Comments"
        className="sheet-enter fixed inset-x-0 bottom-0 z-30 flex max-h-[75dvh] flex-col rounded-t-2xl border-t border-stone-200 bg-white shadow-2xl shadow-stone-900/15 md:top-14 md:right-0 md:left-auto md:max-h-none md:w-96 md:rounded-none md:border-t-0 md:border-l dark:border-stone-800 dark:bg-stone-900"
      >
        <div className="flex items-center justify-between px-4 pt-3">
          <h2 ref={heading} tabIndex={-1} className="text-base font-semibold outline-none">
            Comments
          </h2>
          <button type="button" onClick={onClose} className={QUIET_BUTTON}>
            Close
          </button>
        </div>
        <p role="status" className="sr-only">
          {announced}
        </p>
        <div className="flex-1 space-y-4 overflow-y-auto px-4 pt-2 pb-[calc(1rem+env(safe-area-inset-bottom))]">
          {draft && (
            <NewThread
              // Another passage chosen for the same draft starts without the last one's problem.
              key={`${draft.from}:${draft.anchor}`}
              anchor={draft.anchor}
              drafts={drafts}
              askName={askName}
              onSend={onSend}
              onCancel={onCancelDraft}
            />
          )}
          {threads.length === 0 && !draft && (
            <p className={`text-sm ${MUTED}`}>
              {canComment
                ? 'No comments yet. Select a passage on the page, then choose Comment.'
                : 'No comments on this page.'}
            </p>
          )}
          {threads.map((thread) => (
            <Thread
              key={thread.id}
              thread={thread}
              active={thread.id === shown}
              canComment={canComment}
              canResolve={canResolve}
              ownComments={ownComments}
              drafts={drafts}
              askName={askName}
              onSend={onSend}
              onDelete={(comment, opener) => {
                setAnnounced('')
                setDeleting({ thread, comment, opener })
              }}
            />
          ))}
        </div>
      </aside>
      {deleting && (
        <LinkDialog
          title="Delete your comment?"
          effect={deleteEffect(deleting, threads)}
          confirmLabel="Delete"
          tone="danger"
          onConfirm={async () => {
            await withinTime(
              onSend({
                op: 'delete',
                thread: deleting.thread.id,
                commentId: deleting.comment.id,
              }),
            )
            setAnnounced('Comment deleted.')
          }}
          onClose={() => {
            setDeleting(null)
            setAsked(deleting)
          }}
        />
      )}
    </>
  )
}

function Thread({
  thread,
  active,
  canComment,
  canResolve,
  ownComments,
  drafts,
  askName,
  onSend,
  onDelete,
}) {
  const [problem, setProblem] = useState(null)
  const send = async (operation) => {
    setProblem(null)
    try {
      await onSend(operation)
    } catch (error) {
      setProblem(problemText(error))
      throw error
    }
  }
  const [resolving, setResolving] = useState(false)
  const running = useRef(false)
  const resolve = async () => {
    if (running.current) return
    running.current = true
    setResolving(true)
    try {
      await send({ op: 'resolve', thread: thread.id })
    } catch {
      // The thread shows why.
    } finally {
      running.current = false
      setResolving(false)
    }
  }
  return (
    <article
      data-thread={thread.id}
      tabIndex={-1}
      aria-label={`Comments on ${thread.title}`}
      className={`rounded-xl border p-3 transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-indigo-500 ${
        active
          ? 'border-indigo-300 bg-indigo-50/40 dark:border-indigo-700 dark:bg-indigo-950/30'
          : 'border-stone-200 dark:border-stone-700'
      }`}
    >
      <p className={`border-l-2 border-amber-300 pl-2 text-sm italic ${MUTED}`}>{thread.title}</p>
      <ul className="mt-2 space-y-2">
        {thread.comments.map((comment) => (
          <li key={comment.id} className="text-[0.9375rem]">
            <div className="flex items-baseline justify-between gap-2">
              <span className="min-w-0 font-semibold break-words text-stone-900 dark:text-stone-50">
                {comment.writer}
              </span>
              {canComment && ownComments.has(comment.id) && (
                <button
                  type="button"
                  onClick={(event) => onDelete(comment, event.currentTarget)}
                  disabled={resolving}
                  aria-haspopup="dialog"
                  aria-label={`Delete your comment: ${excerptOf(comment.text)}`}
                  // A full touch target that leaves the row's height alone.
                  className={`${QUIET_BUTTON} -my-3 -mr-2 shrink-0`}
                >
                  Delete
                </button>
              )}
            </div>
            <p className="break-words whitespace-pre-wrap text-stone-700 dark:text-stone-200">
              {comment.text}
            </p>
          </li>
        ))}
      </ul>
      {problem && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-300">
          <span aria-hidden="true">⚠ </span>
          {problem}
        </p>
      )}
      {canComment && (
        <Composer
          label={`Reply to ${thread.title}`}
          placeholder="Reply"
          submitLabel="Reply"
          drafts={drafts}
          draftKey={thread.id}
          askName={askName}
          onSubmit={(text, displayName) =>
            send({ op: 'reply', thread: thread.id, text, displayName })
          }
        >
          {canResolve && (
            <button
              type="button"
              onClick={resolve}
              disabled={resolving}
              aria-busy={resolving || undefined}
              className={QUIET_BUTTON}
            >
              {resolving ? 'Resolving…' : 'Resolve'}
            </button>
          )}
        </Composer>
      )}
    </article>
  )
}

function NewThread({ anchor, drafts, askName, onSend, onCancel }) {
  const [problem, setProblem] = useState(null)
  return (
    <section className="rounded-xl border border-indigo-300 p-3 dark:border-indigo-700">
      <p className={`border-l-2 border-amber-300 pl-2 text-sm italic ${MUTED}`}>“{anchor}”</p>
      {problem && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-300">
          <span aria-hidden="true">⚠ </span>
          {problem}
        </p>
      )}
      <Composer
        label="New comment"
        placeholder="Add a comment"
        submitLabel="Comment"
        autoFocus
        drafts={drafts}
        draftKey="new"
        askName={askName}
        onSubmit={async (text, displayName) => {
          setProblem(null)
          try {
            await onSend({ op: 'start', anchor, text, displayName })
          } catch (error) {
            setProblem(problemText(error))
            throw error
          }
        }}
      >
        <button
          type="button"
          onClick={() => {
            drafts.delete('new')
            onCancel()
          }}
          className={QUIET_BUTTON}
        >
          Cancel
        </button>
      </Composer>
    </section>
  )
}

const EMPTY_DRAFT = { text: '', name: '' }

// The server refuses a comment longer than this, in characters (code points).
const MAX_COMMENT_CHARS = 20000
// The count shows from here on, so the limit is in view before it is reached.
const COUNT_FROM = MAX_COMMENT_CHARS * 0.9
const LIMIT_TEXT = MAX_COMMENT_CHARS.toLocaleString('en')

// A comment field; the first comment from this browser also asks for an optional name.
// Its text and name live in `drafts` under `draftKey` until a send succeeds.
function Composer({
  label,
  placeholder,
  submitLabel,
  autoFocus,
  drafts,
  draftKey,
  askName,
  onSubmit,
  children,
}) {
  const [{ text, name }, setDraft] = useState(() => drafts.get(draftKey) ?? EMPTY_DRAFT)
  const [pending, setPending] = useState(false)
  const nameField = useId()
  const limitNote = useId()
  const field = useRef(null)
  const length = [...text.trim()].length
  const tooLong = length > MAX_COMMENT_CHARS
  const edit = (change) =>
    setDraft((current) => {
      const next = { ...current, ...change }
      drafts.set(draftKey, next)
      return next
    })
  const submit = async (event) => {
    event.preventDefault()
    if (!text.trim() || pending) return
    if (tooLong) {
      field.current.focus()
      return
    }
    setPending(true)
    try {
      await onSubmit(text.trim(), askName ? name.trim() : undefined)
      drafts.delete(draftKey)
      setDraft(EMPTY_DRAFT)
    } catch {
      // The thread shows why.
    } finally {
      setPending(false)
    }
  }
  return (
    <form onSubmit={submit} className="mt-3 space-y-2">
      {askName && (
        <div>
          <label htmlFor={nameField} className={`text-sm ${MUTED}`}>
            Your name (optional), shown with your comments
          </label>
          <input
            id={nameField}
            autoComplete="name"
            value={name}
            onChange={(event) => edit({ name: event.target.value })}
            className={`${INPUT} mt-1`}
          />
        </div>
      )}
      <textarea
        ref={field}
        aria-label={label}
        aria-invalid={tooLong || undefined}
        aria-describedby={length >= COUNT_FROM ? limitNote : undefined}
        placeholder={placeholder}
        autoFocus={autoFocus}
        rows={2}
        value={text}
        onChange={(event) => edit({ text: event.target.value })}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !isComposing(event)) {
            submit(event)
          }
        }}
        className={`${INPUT} min-h-16 py-2 ${tooLong ? 'border-red-600 dark:border-red-400' : ''}`}
      />
      {length >= COUNT_FROM && (
        <div id={limitNote} className="flex flex-wrap justify-between gap-x-3 text-sm">
          {tooLong ? (
            <p role="alert" className="text-red-700 dark:text-red-300">
              <span aria-hidden="true">⚠ </span>
              Too long to send. Comments are at most {LIMIT_TEXT} characters.
            </p>
          ) : (
            <p className={MUTED}>Comments are at most {LIMIT_TEXT} characters.</p>
          )}
          <p
            className={`ml-auto tabular-nums ${tooLong ? 'text-red-700 dark:text-red-300' : MUTED}`}
          >
            {length.toLocaleString('en')} / {LIMIT_TEXT}
          </p>
        </div>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        {children}
        <button
          type="submit"
          disabled={pending || !text.trim()}
          aria-keyshortcuts={IS_APPLE ? 'Meta+Enter' : 'Control+Enter'}
          title={`${submitLabel} (${IS_APPLE ? '⌘↩' : 'Ctrl+Enter'})`}
          className={PRIMARY_BUTTON}
        >
          {pending ? 'Sending…' : submitLabel}
        </button>
      </div>
    </form>
  )
}
