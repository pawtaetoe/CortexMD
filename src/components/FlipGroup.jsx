import { Component, createRef } from 'react'
import { measure, play } from '../flip.js'
import { movedPath } from '../pageMoves.js'

// A box whose rows (`data-flip` elements, keyed by its value) slide to their new places
// when any of `watch` changes (docs/03 §4). A class, as only `getSnapshotBeforeUpdate`
// measures the page just before React changes it.
// - `moves`: page moves (`[{ from, to }]`) the change made, so a moved row slides from its
//   old place; keys are page paths.
// Rows hidden in a folded tree are left out, and nothing slides when a change unfolds one:
// unfolding stays instant.
export class FlipGroup extends Component {
  box = createRef()

  getSnapshotBeforeUpdate(previous) {
    const { watch, moves } = this.props
    if (watch.every((value, index) => value === previous.watch[index])) return null
    const fresh = moves !== previous.moves ? moves : []
    const keyOf = (key) => movedPath(key, fresh)
    const shown = this.rows(keyOf, false)
    return {
      before: measure(shown, this.box.current),
      folded: new Set(this.rows(keyOf, true).keys()),
      // Rows the user moved, by their keys after.
      moved: new Set([...shown.keys()].filter((key) => key !== shown.get(key).dataset.flip)),
    }
  }

  componentDidUpdate(_previous, _state, snapshot) {
    if (!snapshot) return
    const shown = this.rows((key) => key, false)
    if ([...shown.keys()].some((key) => snapshot.folded.has(key))) return
    play(snapshot.before, shown, this.box.current, snapshot.moved)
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
