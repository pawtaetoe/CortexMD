// The web view's controls, in the app's own palette: stone neutrals, one indigo accent,
// 120 ms colour changes, and touch-sized targets (44 px) for phones.

const FOCUS =
  'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-500'

export const PRIMARY_BUTTON = `inline-flex min-h-11 items-center justify-center rounded-lg bg-indigo-600 px-4 text-base font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 disabled:opacity-60 ${FOCUS}`

export const QUIET_BUTTON = `inline-flex min-h-11 items-center justify-center gap-1.5 rounded-lg px-3 text-sm font-medium text-stone-600 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-900 disabled:opacity-60 dark:text-stone-300 dark:hover:bg-stone-800 dark:hover:text-stone-50 ${FOCUS}`

export const DANGER_BUTTON = `inline-flex min-h-11 items-center justify-center rounded-lg bg-red-700 px-4 text-base font-medium text-white transition-colors duration-[120ms] hover:bg-red-800 disabled:opacity-60 ${FOCUS}`

export const INPUT = `w-full min-h-11 rounded-lg border border-stone-300 bg-white px-3 text-base text-stone-900 placeholder:text-stone-400 transition-colors duration-[120ms] focus:border-indigo-500 focus:outline-2 focus:outline-indigo-500/30 dark:border-stone-700 dark:bg-stone-900 dark:text-stone-50`

export const MUTED = 'text-stone-500 dark:text-stone-400'
