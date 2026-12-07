import { Component, createRef } from 'react'
import { measure, play } from './flip.js'
import { keyMover } from '../pages/pageMoves.js'

// Pinned rows' key prefix; the rest is the page's path.
const PINNED = 'pinned:'
// A row's identity: a folder (`a/b`) and its page (`a/b.md`) are one row, kept as either
// comes or goes.
const sameRow = (key) => key.replace(/\.md$/, '')

// A box whose rows (`data-flip` elements, keyed by its value) slide to their new places
// when any of `watch` changes (docs/03 §4). A class, as only `getSnapshotBeforeUpdate`
// measures the page just before React changes it.
// - `moves`: page moves (`[{ from, to }]`) the change made, so a moved row slides from its
//   old place; keys are page paths or folder keys, pinned ones after `pinned:`.
// - `settled`: whether the rows are the list itself, not loading or search results; rows
//   new to a list settled before and after fade in.
// Rows hidden in a folded tree are left out, and nothing moves when a change unfolds one:
// unfolding stays instant.
export class FlipGroup extends Component {
  box = createRef()

  getSnapshotBeforeUpdate(previous) {
    const { watch, moves, settled } = this.props
    if (watch.every((value, index) => value === previous.watch[index])) return null
    const movedKey = keyMover(moves !== previous.moves ? moves : [])
    const keyOf = (key) =>
      key.startsWith(PINNED) ? PINNED + movedKey(key.slice(PINNED.length)) : movedKey(key)
    const shown = this.rows(keyOf, false)
    return {
      before: measure(shown, this.box.current),
      folded: new Set(this.rows(keyOf, true).keys()),
      // Rows the user moved, by their keys after.
      moved: new Set([...shown.keys()].filter((key) => key !== shown.get(key).dataset.flip)),
      // Rows shown before, by their keys after, if new ones may fade in.
      known: previous.settled && settled ? new Set([...shown.keys()].map(sameRow)) : null,
    }
  }

  componentDidUpdate(_previous, _state, snapshot) {
    if (!snapshot) return
    const shown = this.rows((key) => key, false)
    if ([...shown.keys()].some((key) => snapshot.folded.has(key))) return
    const { known } = snapshot
    const added = known
      ? new Map([...shown].filter(([key]) => !known.has(sameRow(key))))
      : undefined
    play(snapshot.before, shown, this.box.current, snapshot.moved, added)
  }

  // Rows as a Map of `keyOf(key)` to element: those in folded pages when `folded`, else
  // the shown ones.
  rows(keyOf, folded) {
    const rows = new Map()
    for (const row of this.box.current.querySelectorAll('[data-flip]')) {
      if (Boolean(row.closest('[inert]')) === folded) rows.set(keyOf(row.dataset.flip), row)
    }
    return rows
  }

  render() {
    return (
      <div ref={this.box} className={this.props.className}>
        {this.props.children}
      </div>
    )
  }
}
