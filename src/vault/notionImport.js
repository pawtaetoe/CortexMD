// Words for Import from Notion (docs/03 §6) as the window shows it.

const plural = (count, one, many = `${one}s`) => `${count} ${count === 1 ? one : many}`

// The notice while an import runs, from its last `{ done, total }`.
export function importProgressText({ done, total }) {
  return `Importing from Notion… ${done} of ${plural(total, 'page')}`
}

// Read out when an import ends, from vault.js `importNotion`'s result.
export function importedText({ pages, unresolved, unsupported, leftOut }) {
  const missed = unresolved + unsupported + leftOut
  const imported = `Imported ${plural(pages, 'page')} from Notion`
  return missed ? `${imported}. Its report lists ${plural(missed, 'thing')} to check.` : imported
}
