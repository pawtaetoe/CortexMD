import { embedKind } from '../editor/embeds.js'
import { MAX_FILE_BYTES } from '../editor/extensions/fileImport.js'

// The picture types the vault takes as a cover (FileKind::is_image in vault-core).
const COVER_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/svg+xml']

// Why `file` can't be a cover, or null when it can. The vault checks the bytes again.
export function coverFileProblem(file) {
  const typed = file.type ? COVER_TYPES.includes(file.type) : embedKind(file.name) === 'image'
  if (!typed) return `${file.name} isn’t a PNG, JPEG, GIF, WebP or SVG image.`
  if (file.size > MAX_FILE_BYTES) {
    return `${file.name} is over 100 MB, the largest file a note can hold.`
  }
  return null
}

// Opens the system picker for one image; `onPick(file)` runs only if one is chosen.
export function pickCoverImage(onPick) {
  const input = document.createElement('input')
  input.type = 'file'
  input.accept = COVER_TYPES.join(',')
  input.addEventListener('change', () => input.files[0] && onPick(input.files[0]), { once: true })
  input.click()
}
