import { useId } from 'react'

// "On this page": the open page's headings, each a button that goes to it. Buttons, not
// `#anchor` links: the address hash names the open page.
// - `headings`: from `headingsOf`; none shows nothing.
// - `onGo(index)`: scrolls to the heading at `index` and moves focus to it.
export function PageOutline({ headings, onGo, className = '' }) {
  const id = useId()
  if (headings.length === 0) return null
  return (
    <nav aria-labelledby={id} className={className}>
      <h2
        id={id}
        className="px-2 pb-1 text-xs font-semibold tracking-wide text-stone-500 uppercase dark:text-stone-400"
      >
        On this page
      </h2>
      <ul className="space-y-0.5">
        {headings.map((heading, index) => (
          <li key={index}>
            <button
              type="button"
              onClick={() => onGo(index)}
              className={`flex min-h-11 w-full items-center rounded-lg py-1.5 pr-2 text-left text-sm break-words text-stone-600 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-900 focus-visible:outline-2 focus-visible:outline-indigo-500 md:min-h-9 dark:text-stone-300 dark:hover:bg-stone-800/60 dark:hover:text-stone-50 ${
                heading.level === 3 ? 'pl-6' : 'pl-2'
              }`}
            >
              <span className="min-w-0">{heading.text}</span>
            </button>
          </li>
        ))}
      </ul>
    </nav>
  )
}
