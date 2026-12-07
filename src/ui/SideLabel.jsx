// Which side a page is on, Server or Local, beside its title.
export function SideLabel({ side }) {
  return (
    <span className="shrink-0 rounded bg-stone-100 px-1.5 text-xs text-stone-600 dark:bg-stone-800 dark:text-stone-300">
      <span className="sr-only">, on </span>
      {side}
    </span>
  )
}
