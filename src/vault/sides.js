// A page on the Server side is named `server:` + its path in the server's vault; a Local
// page by its path alone (src-tauri/src/sides.rs). `:` can't be in a page name, so the
// prefix is never part of one.

export const SERVER_PREFIX = 'server:'

export const SIDE_LABELS = { local: 'Local', server: 'Server' }

export const sideOf = (path) => (path?.startsWith(SERVER_PREFIX) ? 'server' : 'local')

// The path inside its own side's vault, as links and files name it.
export const plainPath = (path) =>
  path.startsWith(SERVER_PREFIX) ? path.slice(SERVER_PREFIX.length) : path

// `path` inside `side`'s vault, as the app names it.
export const onSide = (side, path) => (side === 'server' ? SERVER_PREFIX + path : path)

// The name the file commands take for `src` embedded in the page at `page`: `server:` in
// front on the Server side.
export const attachmentOf = (page, src) => onSide(sideOf(page), src)
