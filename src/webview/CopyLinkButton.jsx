import { useEffect, useRef, useState } from 'react'
import { copyText } from './copyText.js'
import { MUTED, QUIET_BUTTON } from './styles.js'

// How long "Copied" shows after a copy.
const COPIED_MS = 2000

// Copies the address of the open page, its `#path` included, to share that one page.
// - `onFailed()`: nothing could copy, e.g. no Clipboard API off HTTPS and no fallback.
export function CopyLinkButton({ onFailed }) {
  const [copied, setCopied] = useState(false)
  const timer = useRef(null)

  useEffect(() => () => clearTimeout(timer.current), [])

  const copy = async () => {
    if (!(await copyText(window.location.href))) {
      setCopied(false)
      onFailed()
      return
    }
    setCopied(true)
    clearTimeout(timer.current)
    timer.current = setTimeout(() => setCopied(false), COPIED_MS)
  }

  return (
    <>
      <button type="button" onClick={copy} className={`${QUIET_BUTTON} shrink-0`}>
        {/* Both labels hold the width, so the bar doesn't shift; the name stays Copy link. */}
        <span className="grid">
          <span className={`col-start-1 row-start-1 ${copied ? 'opacity-0' : ''}`}>Copy link</span>
          <span
            aria-hidden="true"
            className={`col-start-1 row-start-1 ${copied ? '' : 'invisible'} ${MUTED}`}
          >
            ✓ Copied
          </span>
        </span>
      </button>
      <span role="status" className="sr-only">
        {copied ? 'Link to this page copied' : ''}
      </span>
    </>
  )
}
