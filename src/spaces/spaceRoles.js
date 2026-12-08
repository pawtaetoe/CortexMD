import { spaceOf } from '../vault/sides.js'

// What each role may do in a space (docs/06 §2), as the app shows it.

export const ROLE_LABELS = { owner: 'Owner', editor: 'Editor', viewer: 'Viewer' }

// The roles an owner gives members; ownership moves only by Transfer ownership….
export const MEMBER_ROLES = ['editor', 'viewer']

// Agent access choices for a space (docs/06 §4), in the order the menu lists them.
export const AGENT_ACCESS = [
  { id: 'read_write', label: 'Read and write' },
  { id: 'read_only', label: 'Read only' },
  { id: 'none', label: 'None' },
]

// Whether `space`'s pages open read-only here: a viewer's, or an archived space's.
export const spaceReadOnly = (space) => space.role === 'viewer' || Boolean(space.archived)

// Why `space`'s pages can't be changed, for tooltips and the banner above them.
export function spaceReadOnlyHint(space) {
  return space.archived
    ? `“${space.name}” is archived, so its pages can be read but not changed.`
    : `You’re a viewer in “${space.name}”, so you can read its pages but not change them.`
}

// The listed space holding the page at `path`, or null.
export const spaceHolding = (spaces, path) => {
  const slug = spaceOf(path)
  return slug === null ? null : (spaces.find((space) => space.slug === slug) ?? null)
}
