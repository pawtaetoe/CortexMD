// Saves a write link's open page (docs/06 §10, Editing): online only, each save sending the
// file with the `rev` it was loaded at, for the server's three-way merge. The frontmatter and
// review block go back as loaded; only the body is edited here. The server ignores the block
// sent, yet an older server would read a missing one as deleted comments.
// - `api`, `path`: where it saves.
// - `loaded`: `{ text, rev }` as `api/page` gave it.
// - `currentBody()`: the editor's body Markdown, as the codec writes it.
// - `onChange(state)`: `{ kind }`: 'saved', 'saving', 'error' (`error`), or 'conflict' (`mine`,
//   the text this browser tried to save).
// - `onReplace(note)`: show `{ body, review, threads }` in place of the editor's text.
// - `onLost(error)`: the session ended or the link went.
// - `displayName()`: the reader's name for the page's history, or undefined.
import { joinNote, splitNote } from './noteText.js'

const SAVE_DELAY_MS = 800

export class PageSaver {
  #timer = null
  #running = null
  #again = false

  constructor({
    api,
    path,
    loaded,
    currentBody,
    onChange,
    onReplace,
    onLost,
    displayName = () => undefined,
    delayMs,
  }) {
    this.api = api
    this.path = path
    this.displayName = displayName
    this.currentBody = currentBody
    this.onChange = onChange
    this.onReplace = onReplace
    this.onLost = onLost
    this.delayMs = delayMs ?? SAVE_DELAY_MS
    this.#take(loaded)
    // The body as the codec writes it, so loading alone never saves.
    this.savedBody = currentBody()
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

  schedule() {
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
    })
    return this.#running
  }

  async #saveLoop() {
    do {
      this.#again = false
      if (!this.hasUnsaved) return
      await this.#saveOnce()
    } while (this.#again && this.state?.kind !== 'error')
  }

  async #saveOnce() {
    const body = this.currentBody()
    const sent = this.fileWith(body)
    this.#report({ kind: 'saving' })
    let saved
    try {
      saved = await this.api.savePage(this.path, sent, this.rev, this.displayName())
    } catch (error) {
      this.#failed(error, body)
      return
    }
    if (saved.text === sent) {
      this.#take(saved)
      this.savedBody = body
    } else if (this.currentBody() === body) {
      // Others' edits came in with the merge: show the merged text.
      this.#take(saved)
      this.#replace()
    } else {
      // Typed meanwhile: the next save merges from the same base, carrying both.
      this.savedBody = body
      this.#again = true
    }
    this.#report({ kind: 'saved' })
  }

  #failed(error, body) {
    if (error?.locked || error?.notFound) {
      this.#report({ kind: 'error', error })
      this.onLost(error)
      return
    }
    if (error?.code === 'CONFLICT' && typeof error.body?.text === 'string') {
      // The server's text stays; this browser's version shows beside it to re-apply.
      this.#take(error.body)
      this.#replace()
      this.#report({ kind: 'conflict', mine: body })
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
    this.#take(loaded)
    this.#replace()
    return true
  }

  #report(state) {
    this.state = state
    this.onChange(state)
  }

  stop() {
    clearTimeout(this.#timer)
  }
}
