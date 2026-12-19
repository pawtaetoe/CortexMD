import { useState } from 'react'
import { PRIMARY_BUTTON } from './styles.js'

// A short message alone in the middle of the window, for the states before any page shows.
export function Notice({ title, children, role }) {
  return (
    <main className="view-enter flex min-h-dvh items-center justify-center px-6 py-12">
      <div role={role} className="w-full max-w-sm">
        <h1 className="text-xl font-semibold tracking-tight text-stone-900 dark:text-stone-50">
          {title}
        </h1>
        {children}
      </div>
    </main>
  )
}

// Revoked, expired and unknown links all look the same, saying nothing of the page, its
// owner or the server (docs/06 §10, Decided Defaults 11).
export function GonePage() {
  return (
    <Notice title="This link no longer works">
      <p className="mt-2 text-base text-stone-600 dark:text-stone-300">
        Ask whoever sent it for a new one.
      </p>
    </Notice>
  )
}

// `onRetry` may answer a promise: the button stays busy until it settles, so one press reads once.
export function LoadFailed({ onRetry }) {
  const [retrying, setRetrying] = useState(false)
  const retry = async () => {
    setRetrying(true)
    try {
      await onRetry()
    } finally {
      setRetrying(false)
    }
  }
  return (
    <Notice title="Couldn’t load this page" role="alert">
      <p className="mt-2 text-base text-stone-600 dark:text-stone-300">
        Check your connection, then try again.
      </p>
      <button
        type="button"
        onClick={retry}
        disabled={retrying}
        aria-busy={retrying || undefined}
        className={`${PRIMARY_BUTTON} mt-6`}
      >
        {retrying ? 'Trying again…' : 'Try again'}
      </button>
    </Notice>
  )
}

// A still outline of the view while the link's first answer comes, never a pulse.
export function LoadingView() {
  return (
    <div aria-busy="true" aria-label="Loading" className="flex min-h-dvh flex-col">
      <div className="h-14 border-b border-stone-200 dark:border-stone-800" />
      <div className="mx-auto w-full max-w-(--note-width) px-6 pt-12" aria-hidden="true">
        <div className="h-8 w-2/3 rounded-md bg-stone-100 dark:bg-stone-800" />
        <div className="mt-8 h-4 w-full rounded bg-stone-100 dark:bg-stone-800" />
        <div className="mt-3 h-4 w-11/12 rounded bg-stone-100 dark:bg-stone-800" />
        <div className="mt-3 h-4 w-4/5 rounded bg-stone-100 dark:bg-stone-800" />
      </div>
    </div>
  )
}
