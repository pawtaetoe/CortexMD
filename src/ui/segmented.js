// One strip split into choices (the S/M/L note width), as a menu or a radio group.
export const segmentedTrack = 'flex gap-0.5 rounded-lg bg-stone-100 p-0.5 dark:bg-stone-800'

// A choice on the strip; `highlighted` while the keyboard is on it.
export function segmentClass(checked, highlighted) {
  const tone = checked
    ? 'bg-white font-medium text-stone-900 shadow-sm dark:bg-stone-600 dark:text-stone-50'
    : 'text-stone-600 hover:text-stone-900 dark:text-stone-300 dark:hover:text-stone-50'
  const ring = highlighted ? 'ring-2 ring-indigo-400 ring-inset dark:ring-indigo-300' : ''
  return `flex-1 cursor-pointer rounded-md py-1 text-center text-sm outline-none transition-colors duration-[120ms] ${tone} ${ring}`
}
