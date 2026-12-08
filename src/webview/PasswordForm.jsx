import { useId, useState } from 'react'
import { Notice } from './StatusPages.jsx'
import { INPUT, PRIMARY_BUTTON } from './styles.js'

// Why an unlock failed, in words beside the field.
export function unlockProblem(error) {
  if (error?.status === 401) return 'That password isn’t right.'
  if (error?.status === 429) return 'Too many tries. Wait a minute, then try again.'
  return 'Couldn’t reach the server. Check your connection, then try again.'
}

// A password link before its session (docs/06 §10, Decided Defaults 10): no page title, owner
// or preview, only the field. A right password sets the session cookie, then `onUnlocked()`.
export function PasswordForm({ api, onUnlocked }) {
  const [password, setPassword] = useState('')
  const [pending, setPending] = useState(false)
  const [problem, setProblem] = useState(null)
  const field = useId()
  const hint = useId()

  const submit = async (event) => {
    event.preventDefault()
    if (!password || pending) return
    setPending(true)
    setProblem(null)
    try {
      await api.unlock(password)
      await onUnlocked()
    } catch (error) {
      setProblem(unlockProblem(error))
      setPending(false)
    }
  }

  return (
    <Notice title="Enter the password">
      <p className="mt-2 text-base text-stone-600 dark:text-stone-300">
        This shared page needs a password to open.
      </p>
      <form onSubmit={submit} className="mt-6" noValidate>
        <label htmlFor={field} className="text-sm font-medium text-stone-700 dark:text-stone-200">
          Password
        </label>
        <input
          id={field}
          type="password"
          autoComplete="current-password"
          autoFocus
          value={password}
          onChange={(event) => setPassword(event.target.value)}
          aria-invalid={problem ? true : undefined}
          aria-describedby={problem ? hint : undefined}
          className={`${INPUT} mt-1.5 ${problem ? 'border-red-600 dark:border-red-400' : ''}`}
        />
        <p id={hint} role="alert" className="mt-2 min-h-5 text-sm text-red-700 dark:text-red-300">
          {problem && (
            <>
              <span aria-hidden="true">⚠ </span>
              {problem}
            </>
          )}
        </p>
        <button
          type="submit"
          disabled={pending || !password}
          className={`${PRIMARY_BUTTON} mt-2 w-full`}
        >
          {pending ? 'Opening…' : 'Open'}
        </button>
      </form>
    </Notice>
  )
}
