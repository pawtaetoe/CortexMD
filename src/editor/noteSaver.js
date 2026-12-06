// Debounced, one-at-a-time saves of a note's frontmatter and body (docs/03 §2, "Editor Saves"):
// - Saves only after a real edit, so opening a note never rewrites it.
// - Property edits wait in a queue and are written into the frontmatter at save time,
//   so each save sends one consistent frontmatter and body over one base.
// - A property edit the frontmatter refuses is dropped and shown as reverted; the body
//   still saves.
// - A clean merge is shown only if nothing changed meanwhile; otherwise the old base is
//   kept, so the next save merges against disk again instead of dropping the other change.
// - A conflict or deletion keeps the edits in a copy, and the editor shows the file as it is.
// - A note another app holds open (FILE_IN_USE) is saved again every few seconds while the
//   editor shows it, with the error kept on show meanwhile; typing waits for that try.

// Pause before saving again a note another app held open.
export const IN_USE_RETRY_MS = 5000

// Why `exclusive` did not run: the note's edits are not saved.
export const UNSAVED_EDITS = {
  code: 'UNSAVED_EDITS',
  message:
    'Your latest changes couldn’t be saved, so nothing else was changed. Try again once they save.',
}

export class NoteSaver {
  #base
  #frontmatter
  #properties
  #edits = new Map()
  // Keys written into `#frontmatter` but not yet saved.
  #unsavedKeys = new Set()
  #save
  #editFrontmatter
  #currentBody
  #applyNote
  #report
  #delayMs
  #timer = null
  #inFlight = null
  #queued = false
  #closed = false
  // A save found the note held open, and `#timer` tries again.
  #retrying = false
  // The editor is gone: a held note is not saved again on its own.
  #left = false
  // The body as the editor showed `#base`: a file another app wrote may differ from it only
  // in Markdown spelling, which is not an edit.
  #shownBody

  // - `base`: the loaded `{ frontmatter, body, review, properties }`.
  // - `save(base, frontmatter, body)`: resolves to a save result (see `saveNote` in vault.js).
  // - `editFrontmatter(frontmatter, edits)`: resolves to `{ frontmatter, properties }`.
  // - `currentBody()`: the editor's body now.
  // - `applyNote({ body?, properties })`: shows what came from disk; no `body` keeps the text.
  // - `report(status)`: `{ kind: 'saving' | 'saved' | 'conflict' | 'deleted' | 'error' |
  //   'propertyRefused', ... }`; `saved` carries the property `keys` it wrote.
  constructor({ base, save, editFrontmatter, currentBody, applyNote, report, delayMs }) {
    this.#base = base
    this.#frontmatter = base.frontmatter
    this.#properties = base.properties
    this.#save = save
    this.#editFrontmatter = editFrontmatter
    this.#currentBody = currentBody
    this.#applyNote = applyNote
    this.#report = report
    this.#delayMs = delayMs
    // The editor already shows `base`.
    this.#shownBody = currentBody()
  }

  // The save or exclusive write running now, which never rejects; null when none is.
  get running() {
    return this.#inFlight
  }

  // The note as last loaded or saved.
  get base() {
    return this.#base
  }

  // True while edits wait to be saved, or after a save failed.
  get hasUnsaved() {
    return !this.#closed && this.#dirty()
  }

  // Shows `note`, written by someone else (a restore), as the new base. Only call it with
  // nothing unsaved, after `flush`. A note restored after deletion saves again.
  replaceWith(note) {
    clearTimeout(this.#timer)
    this.#closed = false
    this.#retrying = false
    this.#base = note
    this.#frontmatter = note.frontmatter
    this.#properties = note.properties
    this.#edits.clear()
    this.#unsavedKeys.clear()
    this.#applyNote(note)
    this.#shownBody = this.#currentBody()
  }

  // Shows `note`, changed on disk by another app, unless something here is still to be
  // saved; then the next save merges it instead (docs/03 §2). Returns whether it showed it.
  adoptExternal(note) {
    const busy = this.#closed || this.#inFlight || this.#dirty()
    if (busy || note.rev === this.#base.rev) return false
    this.replaceWith(note)
    return true
  }

  // Runs `write(base)`, a write of its own to the note, with saves held meanwhile:
  // - Edits waiting are saved first; it rejects with UNSAVED_EDITS if they cannot be.
  // - `write` starts while the editor shows exactly `base`, and resolves to the note it wrote.
  // - Edits made while it runs save afterwards, over that note.
  async exclusive(write) {
    clearTimeout(this.#timer)
    while (this.#inFlight) await this.#inFlight
    if (this.#closed) throw UNSAVED_EDITS
    const run = this.#writeAlone(write)
    // Flushes wait for it to settle; only the caller sees its failure.
    this.#inFlight = run.then(
      () => {},
      () => {},
    )
    try {
      return await run
    } finally {
      this.#inFlight = null
      if (this.#queued || this.#dirty()) {
        this.#queued = false
        this.schedule()
      }
    }
  }

  async #writeAlone(write) {
    if (this.#dirty()) {
      this.#report({ kind: 'saving' })
      await this.#run()
    }
    if (this.#closed || this.#dirty()) throw UNSAVED_EDITS
    const note = await write(this.#base)
    this.#base = note
    // The write put its own result in the editor, so typing meanwhile still counts as an edit.
    this.#shownBody = note.body
    this.#frontmatter = note.frontmatter
    this.#properties = note.properties
    this.#report({ kind: 'saved', merged: false, keys: [] })
    return note
  }

  // Stops saving for good, as the note is gone (moved to the Bin); edits waiting are dropped.
  close() {
    clearTimeout(this.#timer)
    this.#closed = true
  }

  // Sets (`value`) or removes (`null`) a frontmatter key on the next save.
  setProperty(key, value) {
    if (this.#closed) return
    this.#edits.set(key, value)
    this.schedule()
  }

  // Saves after a pause in edits; while a held note waits to try again, that try saves them.
  schedule() {
    if (this.#closed || this.#retrying) return
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => this.flush(), this.#delayMs)
  }

  // Saves now, or right after the save in flight.
  flush() {
    return this.#flush(true)
  }

  // Saves what is left once, as the editor closes, without trying again on its own after.
  leave() {
    this.#left = true
    return this.flush()
  }

  // `announce`: report Saving…; a retry on its own keeps the error showing, so it isn't
  // read out again each time.
  async #flush(announce) {
    clearTimeout(this.#timer)
    if (this.#closed) return
    if (this.#inFlight) {
      this.#queued = true
      return this.#inFlight
    }
    if (!this.#dirty()) return
    if (announce) this.#report({ kind: 'saving' })
    this.#inFlight = this.#run()
    try {
      await this.#inFlight
    } finally {
      this.#inFlight = null
    }
    if (this.#queued) {
      this.#queued = false
      await this.flush()
    }
  }

  #dirty() {
    return (
      this.#edits.size > 0 ||
      this.#frontmatter !== this.#base.frontmatter ||
      this.#currentBody() !== this.#shownBody
    )
  }

  async #run() {
    const refused = this.#edits.size > 0 ? await this.#applyEdits() : null
    if (refused && !this.#dirty()) {
      this.#report({ kind: 'propertyRefused', error: refused })
      return
    }
    const frontmatter = this.#frontmatter
    const body = this.#currentBody()
    const keys = [...this.#unsavedKeys]
    let result
    this.#retrying = false
    try {
      result = await this.#save(this.#base, frontmatter, body)
    } catch (error) {
      this.#report({ kind: 'error', error })
      if (error?.code === 'FILE_IN_USE' && !this.#left && !this.#closed) {
        this.#retrying = true
        clearTimeout(this.#timer)
        this.#timer = setTimeout(() => this.#flush(false), IN_USE_RETRY_MS)
      }
      return
    }
    if (result.status === 'saved') {
      this.#saved(result, frontmatter, body, keys)
    } else if (result.status === 'conflict') {
      this.#conflict(result)
    } else {
      this.#closed = true
      this.#report({ kind: 'deleted', copy: result.copy })
    }
    if (refused) this.#report({ kind: 'propertyRefused', error: refused })
  }

  // Writes queued edits into `#frontmatter`; returns the error if they were refused.
  async #applyEdits() {
    const edits = [...this.#edits]
    let edited, refused
    try {
      edited = await this.#editFrontmatter(this.#frontmatter, edits)
    } catch (error) {
      refused = error
    }
    // Edits made while waiting stay queued for the next save.
    for (const [key, value] of edits) {
      if (this.#edits.get(key) === value) this.#edits.delete(key)
    }
    if (refused) {
      this.#applyNote({ properties: this.#withPending(this.#properties) })
      return refused
    }
    this.#frontmatter = edited.frontmatter
    this.#properties = edited.properties
    for (const [key] of edits) this.#unsavedKeys.add(key)
    return null
  }

  #saved(result, frontmatter, body, keys) {
    for (const key of keys) this.#unsavedKeys.delete(key)
    const unchanged =
      this.#edits.size === 0 && this.#frontmatter === frontmatter && this.#currentBody() === body
    if (!result.merged || unchanged) {
      this.#base = result.note
      this.#shownBody = body
      // The saved text is normalized (line endings, BOM), so adopt it when nothing moved on.
      if (this.#frontmatter === frontmatter) {
        this.#frontmatter = result.note.frontmatter
        this.#properties = result.note.properties
      }
    } else {
      this.#queued = true
    }
    if (result.merged && unchanged) {
      this.#applyNote(result.note)
      this.#shownBody = this.#currentBody()
    }
    this.#report({ kind: 'saved', merged: result.merged, keys })
  }

  // The saved edits went to the copy; edits made since are kept and reapplied to the disk note.
  #conflict(result) {
    this.#base = result.note
    this.#frontmatter = result.note.frontmatter
    this.#properties = result.note.properties
    this.#unsavedKeys.clear()
    this.#applyNote({ ...result.note, properties: this.#withPending(result.note.properties) })
    this.#shownBody = this.#currentBody()
    if (this.#edits.size > 0) this.#queued = true
    this.#report({ kind: 'conflict', copy: result.copy })
  }

  // Properties as shown: `properties` with the edits still queued on top.
  #withPending(properties) {
    if (properties === null || this.#edits.size === 0) return properties
    return { ...properties, ...Object.fromEntries(this.#edits) }
  }
}
