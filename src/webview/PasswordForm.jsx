import { useId, useState } from 'react'
import { Notice } from './StatusPages.jsx'
import { INPUT, PRIMARY_BUTTON } from './styles.js'

// Why an unlock failed, in words beside the field.
export function unlockProblem(error) {
  if (error?.status === 401) return 'That password isn’t right.'
  if (error?.status === 429) return 'Too many tries. Wait a minute, then try again.'
  return 'Couldn’t reach the server. Check your connection, then try again.'
}

// The password was taken, but the next read still found no session.
const NO_SESSION =
  'The password was right, but this browser didn’t keep the session. Allow cookies for this site and try again.'

// A password link before its session (docs/06 §10, Decided Defaults 10): no page title, owner
// or preview, only the field. A right password sets the session cookie, then `onUnlocked()`,
// which answers the view's next state.
export function PasswordForm({ api, onUnlocked }) {
  const [password, setPassword] = useState('')
  const [pending, setPending] = useState(false)
  // `{ text, wrongField }`: only a refused password marks the field itself.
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
      const next = await onUnlocked()
      if (next?.kind === 'locked') setProblem({ text: NO_SESSION, wrongField: false })
    } catch (error) {
      setProblem({ text: unlockProblem(error), wrongField: true })
    } finally {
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
          aria-invalid={problem?.wrongField ? true : undefined}
          aria-describedby={problem ? hint : undefined}
          className={`${INPUT} mt-1.5 ${problem?.wrongField ? 'border-red-600 dark:border-red-400' : ''}`}
        />
        <p id={hint} role="alert" className="mt-2 min-h-5 text-sm text-red-700 dark:text-red-300">
          {problem && (
            <>
              <span aria-hidden="true">⚠ </span>
              {problem.text}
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
