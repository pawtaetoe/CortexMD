// Switching to another vault folder (docs/03 §5), apart from the UI around it.

import { rememberedAfterMoves } from '../pages/lastNote.js'
import { movesFromRenames } from '../pages/pageMoves.js'

// Opens another vault once the open note's edits are saved, and loads what the new vault
// shows first, so the switch shows as one change.
// - `steps`: `{ flushOpen, open, listNotes, readNote, noteToReopen }`. `flushOpen()`
//   resolves once the open note is saved, rejecting if it can't be; `open()` opens the
//   vault and resolves to its info (vault.js `openChosenVault` or `reopenVault`).
// Resolves to `{ info, items, last }`, `last` being `{ entry, note }` for the note to reopen
// or null, and `items` null if the new vault couldn't be listed. Rejects only before the
// vault opens: once it has, the switch has happened.
export async function switchVault({ flushOpen, open, listNotes, readNote, noteToReopen }) {
  await flushOpen()
  const info = await open()
  let items
  try {
    items = await listNotes()
  } catch {
    // The new vault's sidebar loads its list again, with Retry.
    return { info, items: null, last: null }
  }
  // A last note opening the vault renamed reopens at its new name.
  const moves = movesFromRenames(
    items.map((item) => item.path),
    info.renamed ?? [],
  )
  if (moves.length) rememberedAfterMoves(info.root, moves)
  const entry = noteToReopen(items, info.root)
  let last = null
  if (entry) {
    try {
      last = { entry, note: await readNote(entry.path) }
    } catch {
      // Unreadable now: the vault opens without a note.
    }
  }
  return { info, items, last }
}
