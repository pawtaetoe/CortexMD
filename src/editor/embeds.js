// How an embedded file shows (docs/01 §3). The extension was chosen by sniffing the bytes
// at import, so it is trusted here; an `<img>` never runs a file's scripts either way.
const IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg'])

const extensionOf = (src) => src.slice(src.lastIndexOf('.') + 1).toLowerCase()

// 'image', 'pdf' or 'file' (a card with an Open button).
export function embedKind(src) {
  const extension = extensionOf(src)
  if (IMAGE_EXTENSIONS.has(extension)) return 'image'
  return extension === 'pdf' ? 'pdf' : 'file'
}

// The original file name, else the stored one.
export const embedName = ({ src, name }) => name ?? src

const UNITS = ['KB', 'MB', 'GB']

// `2.4 MB`-style size; whole bytes below a kilobyte.
export function formatSize(bytes) {
  if (bytes < 1024) return `${bytes} B`
  let size = bytes / 1024
  let unit = 0
  while (size >= 1024 && unit < UNITS.length - 1) {
    size /= 1024
    unit += 1
  }
  return `${size < 10 ? size.toFixed(1) : Math.round(size)} ${UNITS[unit]}`
}
