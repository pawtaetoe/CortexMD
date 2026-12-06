// Turns a note's raw history into the versions the history panel lists (docs/03 §4 item 5).
// A history entry records the bytes a write replaced, plus when and by whom it was replaced.
// So version i was saved by the writer of entry i + 1 and lasted until entry i's write.

// A version replaced this soon by its own author was mid-typing, and stays hidden.
export const SESSION_GAP_SECONDS = 5 * 60

export const ACTOR_LABELS = {
  human: 'You',
  agent: 'Agent',
  sync: 'Another device',
  outside: 'Another app',
}

// `history`: `{ current, entries }` as `noteHistory` returns it; `entries` are
// `{ hash, replacedAt, actor, restore, replacedBy }`, newest first, and `current` the file's
// hash now, `null` once deleted.
// `actor` is `human`, `agent`, `sync` or `outside` (another app).
// Returns `{ deleted, deletedBy, current, versions }`:
// - `deletedBy`: who deleted the note, if that is the newest entry; else `null`.
// - `current`: who saved the note as it is now, and when; `null` when unknown (no history,
//   deleted, or recreated since the newest entry).
// - `versions`: `{ hash, savedAt, author, replacedAt }`, newest first; the oldest has a
//   `null` `savedAt` and `author`, as it was saved before history began.
// A version a restore replaced always shows, so the restore can be undone.
export function noteVersions({ current: currentHash, entries }) {
  const versions = entries.map((entry, index) => {
    const older = entries[index + 1]
    return {
      hash: entry.hash,
      savedAt: older?.replacedAt ?? null,
      author: older?.actor ?? null,
      replacedAt: entry.replacedAt,
      replacedBy: entry.actor,
      restoredOver: entry.restore,
    }
  })
  const kept = versions.filter(
    (version) =>
      version.savedAt === null ||
      version.restoredOver ||
      version.replacedBy !== version.author ||
      version.replacedAt - version.savedAt >= SESSION_GAP_SECONDS,
  )
  const deleted = currentHash === null
  // Known only when the newest write produced the file as it is; not after a recreate.
  const current =
    entries.length && !deleted && entries[0].replacedBy === currentHash
      ? { savedAt: entries[0].replacedAt, author: entries[0].actor }
      : null
  const deletedBy = deleted && entries[0]?.replacedBy === null ? entries[0].actor : null
  return {
    deleted,
    deletedBy,
    current,
    versions: kept.map(({ hash, savedAt, author, replacedAt }) => ({
      hash,
      savedAt,
      author,
      replacedAt,
    })),
  }
}

const sameDay = (a, b) =>
  a.getFullYear() === b.getFullYear() &&
  a.getMonth() === b.getMonth() &&
  a.getDate() === b.getDate()

// "Today, 3:42 PM", "Yesterday, 9:05 AM", "Mar 4, 3:42 PM", or with the year when it differs.
export function formatWhen(seconds, now = new Date(), locale = undefined) {
  const date = new Date(seconds * 1000)
  const time = date.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit' })
  const yesterday = new Date(now)
  yesterday.setDate(now.getDate() - 1)
  if (sameDay(date, now)) return `Today, ${time}`
  if (sameDay(date, yesterday)) return `Yesterday, ${time}`
  const day = date.toLocaleDateString(locale, {
    month: 'short',
    day: 'numeric',
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
  })
  return `${day}, ${time}`
}
