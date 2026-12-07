// Line drawings for each block type (slashCommands.js ids), drawn in the text colour.
const LINES = {
  bulletList: (
    <>
      <circle cx="5" cy="7" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="5" cy="12" r="1.25" fill="currentColor" stroke="none" />
      <circle cx="5" cy="17" r="1.25" fill="currentColor" stroke="none" />
      <path d="M9.5 7H20M9.5 12H20M9.5 17H20" />
    </>
  ),
  orderedList: (
    <>
      <path d="M4 5.5 5.5 4.5V10M4 10h3M4 14.5a1.6 1.6 0 0 1 3 .6c0 1.4-3 2-3 3.9h3.2" />
      <path d="M10.5 7H20M10.5 12H20M10.5 17H20" />
    </>
  ),
  taskList: (
    <>
      <rect x="3.5" y="4" width="6" height="6" rx="1.5" />
      <path d="m5 7 1.2 1.2L8.3 6" />
      <rect x="3.5" y="14" width="6" height="6" rx="1.5" />
      <path d="M12.5 7H20M12.5 17H20" />
    </>
  ),
  dueDate: (
    <>
      <rect x="3.5" y="5" width="17" height="15" rx="2.5" />
      <path d="M3.5 10h17M8 3v4M16 3v4M8 14.5h2" />
    </>
  ),
  toggle: (
    <>
      <path d="M4.5 5.5 8 8l-3.5 2.5Z" fill="currentColor" />
      <path d="M11 8h9M11 13h9M11 18h6" />
    </>
  ),
  quote: (
    <>
      <path d="M4.5 5v14" strokeWidth="2.5" />
      <path d="M9.5 7H20M9.5 12H20M9.5 17H16" />
    </>
  ),
  callout: (
    <>
      <rect x="3" y="4.5" width="18" height="15" rx="3" />
      <path d="M8 9.5h8M8 14.5h5" />
    </>
  ),
  divider: <path d="M3 12h18" />,
  codeBlock: <path d="m8.5 7.5-4.5 4.5 4.5 4.5M15.5 7.5l4.5 4.5-4.5 4.5M13.5 5l-3 14" />,
  math: <path d="M17.5 5H6.5l6 7-6 7h11" />,
  mermaid: (
    <>
      <rect x="9" y="3" width="6" height="4.5" rx="1" />
      <rect x="3" y="16.5" width="6" height="4.5" rx="1" />
      <rect x="15" y="16.5" width="6" height="4.5" rx="1" />
      <path d="M12 7.5V12M6 16.5V12h12v4.5" />
    </>
  ),
  page: (
    <>
      <path d="M6.5 3h7l4.5 4.5V20a1 1 0 0 1-1 1h-10.5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Z" />
      <path d="M13.5 3v4.5H18M8.5 12.5h7M8.5 16.5h5" />
    </>
  ),
  linkPage: (
    <>
      <path d="M13.5 3H7a1.5 1.5 0 0 0-1.5 1.5v15A1.5 1.5 0 0 0 7 21h10a1.5 1.5 0 0 0 1.5-1.5V8" />
      <path d="M10 14l8.5-8.5M13.5 5.5h5v5" />
    </>
  ),
  file: (
    <path d="m20 11.5-7.8 7.8a5 5 0 0 1-7-7.1l7.8-7.8a3.3 3.3 0 0 1 4.7 4.7L9.9 16.9a1.7 1.7 0 0 1-2.4-2.3l7.1-7.1" />
  ),
  table: (
    <>
      <rect x="3" y="4.5" width="18" height="15" rx="2" />
      <path d="M3 9.5h18M3 14.5h18M9 4.5v15M15 4.5v15" />
    </>
  ),
}

// Blocks named by letters rather than a drawing.
const LETTERS = { text: 'Aa', heading1: 'H1', heading2: 'H2', heading3: 'H3' }

// The icon for block type `id`, or nothing for an id without one.
export function BlockIcon({ id, className = 'size-4' }) {
  const letters = LETTERS[id]
  if (letters) {
    return (
      <span
        aria-hidden="true"
        className={`inline-flex shrink-0 items-center justify-center text-[0.8em] leading-none font-semibold ${className}`}
      >
        {letters}
      </span>
    )
  }
  const lines = LINES[id]
  if (!lines) return null
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={`shrink-0 ${className}`}
    >
      {lines}
    </svg>
  )
}
