// A page on the Server side is named `server:` + its path in the server's vault, a page in
// a shared space `space:<slug>:` + its path in the space, and a Local page by its path alone
// (crates/app-core/src/sides.rs). `:` can't be in a page name or a slug, so a prefix is never part
// of one. A side is 'local', 'server' or `space:<slug>`.

export const SERVER_PREFIX = 'server:'
export const SPACE_PREFIX = 'space:'

export const SIDE_LABELS = { local: 'Local', server: 'Server' }

// The side of the space with `slug`.
export const spaceSide = (slug) => `${SPACE_PREFIX}${slug}`

export const isSpaceSide = (side) => Boolean(side?.startsWith(SPACE_PREFIX))

// The slug of the space `side` names, or null for Local and Server.
export const slugOfSide = (side) => (isSpaceSide(side) ? side.slice(SPACE_PREFIX.length) : null)

// Where the slug of a space page ends: the `:` after it, or -1 when `path` isn't one.
function spaceEnd(path) {
  return path?.startsWith(SPACE_PREFIX) ? path.indexOf(':', SPACE_PREFIX.length) : -1
}

// The slug of the space holding the page at `path`, or null when it isn't in one.
export function spaceOf(path) {
  const end = spaceEnd(path)
  return end < 0 ? null : path.slice(SPACE_PREFIX.length, end)
}

export function sideOf(path) {
  const slug = spaceOf(path)
  if (slug !== null) return spaceSide(slug)
  return path?.startsWith(SERVER_PREFIX) ? 'server' : 'local'
}

// The path inside its own side's vault, as links and files name it.
export function plainPath(path) {
  if (path.startsWith(SERVER_PREFIX)) return path.slice(SERVER_PREFIX.length)
  const end = spaceEnd(path)
  return end < 0 ? path : path.slice(end + 1)
}

// `path` inside `side`'s vault, as the app names it.
export function onSide(side, path) {
  if (side === 'server') return SERVER_PREFIX + path
  return isSpaceSide(side) ? `${side}:${path}` : path
}

// The name the file commands take for `src` embedded in the page at `page`: its side's
// prefix in front.
export const attachmentOf = (page, src) => onSide(sideOf(page), src)

// Spaces' names by slug, as the last spaces list gave them, so labels name a space as its
// members do; a space not listed yet goes by its slug.
let spaceNames = new Map()

// Keeps the names of `spaces` (`[{ slug, name }]`) for `sideLabel`.
export function rememberSpaceNames(spaces) {
  spaceNames = new Map(spaces.map((space) => [space.slug, space.name]))
}

// What lists call `side`: Local, Server, or the space's name.
export function sideLabel(side) {
  return SIDE_LABELS[side] ?? spaceNames.get(slugOfSide(side)) ?? slugOfSide(side) ?? ''
}
