// One group on the Settings page: its heading and what it does beside its controls, stacked
// on narrow screens.
export function SettingsSection({ id, title, description, children }) {
  return (
    <section
      aria-labelledby={id}
      className="grid gap-x-10 gap-y-3 md:grid-cols-[minmax(0,13rem)_minmax(0,28rem)]"
    >
      <div>
        <h2 id={id} className="text-base font-semibold text-stone-900 dark:text-stone-100">
          {title}
        </h2>
        <p className="mt-1 text-sm text-stone-500 dark:text-stone-400">{description}</p>
      </div>
      <div className="min-w-0 space-y-3">{children}</div>
    </section>
  )
}
