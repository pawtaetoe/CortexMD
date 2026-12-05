// Debounced, one-at-a-time saves of an editor body (docs/03 §2, "Editor Saves"):
// - Saves only after a real edit, so opening a note never rewrites it.
// - A clean merge is shown only if the editor has not moved on; otherwise the old base is
//   kept, so the next save merges against disk again instead of dropping the other change.
// - A conflict or deletion keeps the edits in a copy, and the editor shows the file as it is.
export class NoteSaver {
  #base
  #save
  #currentBody
  #applyBody
  #report
  #delayMs
  #timer = null
  #inFlight = null
  #queued = false
  #closed = false

  // - `base`: the loaded `{ frontmatter, body, review }`.
  // - `save(base, body)`: resolves to a save result (see `saveNote` in vault.js).
  // - `currentBody()`: the editor's body now; `applyBody(body)` replaces it.
  // - `report(status)`: `{ kind: 'saving' | 'saved' | 'conflict' | 'deleted' | 'error', ... }`.
  constructor({ base, save, currentBody, applyBody, report, delayMs }) {
    this.#base = base
    this.#save = save
    this.#currentBody = currentBody
    this.#applyBody = applyBody
    this.#report = report
    this.#delayMs = delayMs
  }

  schedule() {
    if (this.#closed) return
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => this.flush(), this.#delayMs)
  }

  // Saves now, or right after the save in flight.
  async flush() {
    clearTimeout(this.#timer)
    if (this.#closed) return
    if (this.#inFlight) {
      this.#queued = true
      return this.#inFlight
    }
    const body = this.#currentBody()
    if (body === this.#base.body) return
    this.#report({ kind: 'saving' })
    this.#inFlight = this.#run(body)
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

  async #run(body) {
    let result
    try {
      result = await this.#save(this.#base, body)
    } catch (error) {
      this.#report({ kind: 'error', error })
      return
    }
    if (result.status === 'saved') {
      const unchanged = this.#currentBody() === body
      if (!result.merged || unchanged) {
        this.#base = result.note
      } else {
        this.#queued = true
      }
      if (result.merged && unchanged) this.#applyBody(result.note.body)
      this.#report({ kind: 'saved', merged: result.merged })
    } else if (result.status === 'conflict') {
      this.#base = result.note
      this.#applyBody(result.note.body)
      this.#report({ kind: 'conflict', copy: result.copy })
    } else {
      this.#closed = true
      this.#report({ kind: 'deleted', copy: result.copy })
    }
  }
}
