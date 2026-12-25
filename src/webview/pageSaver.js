// Saves a write link's open page (docs/06 §10, Editing): online only, each save sending the
// file with the `rev` it was loaded at, for the server's three-way merge. The frontmatter and
// review block go back as loaded; only the body is edited here. The server ignores the block
// sent, yet an older server would read a missing one as deleted comments.
// - `api`, `path`: where it saves.
// - `loaded`: `{ text, rev }` as `api/page` gave it.
// - `currentBody()`: the editor's body Markdown, as the codec writes it.
// - `onChange(state)`: `{ kind }`: 'saved', 'saving', 'waiting' (the server is busy, and this
//   tries again by itself), 'error' (`error`), or 'conflict' (`mine`, this browser's text, which
//   the server's replaced).
// - `onMerge(base, note)`: bring what changed from the body `base` to `{ body, review }` into the
//   editor's text, keeping what was typed since `base`; false if both changed the same words.
// - `onReplace(note)`: show `{ body, review }` in place of the editor's text.
// - `onUnsaved({ mine, reason })`: text of this browser's that no save stored, to keep: it
//   overlapped another's ('conflict'), or its page had closed when saving failed ('failed').
// - `onStored(body)`: the server has the page with the body `body`.
// - `onLost(error)`: the session ended or the link went.
// - `displayName()`: the reader's name for the page's history, or undefined.
import { joinNote, splitNote } from './noteText.js'

const SAVE_DELAY_MS = 800
// Before the first try after the server was busy; each further one waits twice as long.
const FIRST_WAIT_MS = 2000
const LONGEST_WAIT_MS = 60_000

export class PageSaver {
  #timer = null
  #running = null
  #again = false
  #waitMs = FIRST_WAIT_MS
  #closed = false
  // Leaving with edits not yet saved asks first.
  #ask = (event) => {
    if (this.hasUnsaved) event.preventDefault()
  }

  constructor({
    api,
    path,
    loaded,
    currentBody,
    onChange,
    onMerge,
    onReplace,
    onUnsaved,
    onStored,
    onLost,
    displayName = () => undefined,
    delayMs,
  }) {
    this.api = api
    this.path = path
    this.displayName = displayName
    this.currentBody = currentBody
    this.onChange = onChange
    this.onMerge = onMerge
    this.onReplace = onReplace
    this.onUnsaved = onUnsaved
    this.onStored = onStored
    this.onLost = onLost
    this.delayMs = delayMs ?? SAVE_DELAY_MS
    this.#take(loaded)
    // The body as the codec writes it, so loading alone never saves.
    this.savedBody = currentBody()
    window.addEventListener('beforeunload', this.#ask)
  }

  // A file from the server becomes the base the next save merges from.
  #take({ text, rev }) {
    this.rev = rev
    this.note = splitNote(text)
  }

  // The file with `body` in place of the loaded body; a review block keeps its blank line.
  fileWith(body) {
    const { frontmatter, review } = this.note
    const spaced = review && body ? `${body}\n` : body
    return joinNote({ frontmatter, body: spaced, review })
  }

  get hasUnsaved() {
    return this.currentBody() !== this.savedBody
  }

  get #unsent() {
    return ['error', 'waiting'].includes(this.state?.kind)
  }

  schedule() {
    // Typing never cuts a wait for a busy server short.
    if (this.state?.kind === 'waiting') return
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => this.flush(), this.delayMs)
  }

  // Saves now; resolves once nothing typed so far is left unsaved, or the save failed.
  async flush() {
    clearTimeout(this.#timer)
    if (this.#running) {
      this.#again = true
      return this.#running
    }
    this.#running = this.#saveLoop().finally(() => {
      this.#running = null
      this.#letGo()
    })
    return this.#running
  }

  async #saveLoop() {
    do {
      this.#again = false
      if (!this.hasUnsaved) {
        // What failed to save was taken back.
        if (this.#unsent) this.#report({ kind: 'saved' })
        return
      }
      await this.#saveOnce()
    } while (this.#again && !this.#unsent)
  }

  async #saveOnce() {
    const body = this.currentBody()
    const sent = this.fileWith(body)
    this.#report({ kind: 'saving' })
    let saved
    try {
      saved = await this.api.savePage(this.path, sent, this.rev, this.displayName())
    } catch (error) {
      this.#failed(error)
      return
    }
    this.#waitMs = FIRST_WAIT_MS
    if (saved.text === sent) {
      this.#take(saved)
      this.savedBody = body
    } else if (!this.#bringIn(saved, body)) {
      return
    }
    this.#report({ kind: 'saved' })
  }

  // Shows a file from the server that holds others' changes since the body `base`, around
  // what was typed since. The next save starts from that file: sending the typing against an
  // older one would add again what the server already has. False if it ended in a conflict.
  #bringIn(file, base) {
    this.#take(file)
    const mine = this.currentBody()
    const typed = mine !== base
    // The blank line before the review block is no text of the page's.
    const body = this.note.body.replace(/\n{2,}$/, '\n')
    if (this.onMerge(base, { ...this.note, body })) {
      this.savedBody = typed ? body : this.currentBody()
      this.#again ||= typed
      return true
    }
    this.#replace()
    if (typed) this.#report({ kind: 'conflict', mine })
    return !typed
  }

  #failed(error) {
    if (error?.status === 429) {
      // Typing during this save has set it.
      clearTimeout(this.#timer)
      this.#report({ kind: 'waiting' })
      this.#timer = setTimeout(() => this.flush(), this.#waitMs)
      this.#waitMs = Math.min(2 * this.#waitMs, LONGEST_WAIT_MS)
      return
    }
    if (error?.locked || error?.notFound) {
      this.#report({ kind: 'error', error })
      this.onLost(error)
      return
    }
    if (error?.code === 'CONFLICT' && typeof error.body?.text === 'string') {
      // The server's text stays; this browser's version shows beside it to re-apply.
      const mine = this.currentBody()
      this.#take(error.body)
      this.#replace()
      this.#report({ kind: 'conflict', mine })
      return
    }
    this.#report({ kind: 'error', error })
  }

  #replace() {
    this.onReplace(this.note)
    this.savedBody = this.currentBody()
  }

  // Another browser or the owner changed the page: shown at once while nothing is unsaved.
  // Returns whether it was taken.
  takeIfIdle(loaded) {
    if (this.#running || this.hasUnsaved) return false
    this.#bringIn(loaded, this.savedBody)
    return true
  }

  #report(state) {
    this.state = state
    this.onChange(state)
    if (state.kind === 'saved') this.onStored(this.savedBody)
    if (state.kind === 'conflict') this.onUnsaved({ mine: state.mine, reason: 'conflict' })
    // Nobody sees a closed page's state, and its text goes with this.
    if (this.#closed && state.kind === 'error') {
      this.onUnsaved({ mine: this.currentBody(), reason: 'failed' })
    }
  }

  // Its page closes: what is left is saved, and asked about until then.
  close() {
    this.#closed = true
    return this.flush()
  }

  #letGo() {
    if (this.#closed && this.state?.kind !== 'waiting') {
      window.removeEventListener('beforeunload', this.#ask)
    }
  }
}
