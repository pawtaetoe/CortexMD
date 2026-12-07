import { useEffect, useRef, useState } from 'react'
import { embedKind } from '../embeds.js'
import { describeAttachment } from '../../vault/vault.js'
import { attachmentOf } from '../../vault/sides.js'
import { pickCoverImage } from './coverImage.js'

// The note's cover image as a banner across the page (docs/01 §2, `cover`), with Change and
// Remove. The banner keeps its height while the image loads, so the title never jumps.
// - `cover`: the frontmatter value, `<id>.<ext>` in `.attachments`.
// - `page`: the page's path, naming the side whose `.attachments` holds it.
// - `busy`: a new cover is being stored.
// - `appear`: grow in, for a cover just added rather than one the note opened with.
// - `changeRef`: receives the Change cover button.
// - `onChoose(file)`: a picked image, null while the note can't take one yet.
// - `onRemove()`: the cover is removed, at the click; `onGone()`: the banner has folded away.
// - `readOnly`: the image alone, without Change and Remove.
export function PageCover({
  cover,
  page,
  busy,
  appear,
  changeRef,
  onChoose,
  onRemove,
  onGone,
  readOnly = false,
}) {
  const [leaving, setLeaving] = useState(false)
  const banner = useRef(null)
  const idle = !busy && !leaving && onChoose !== null
  const remove = () => {
    onRemove()
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) onGone()
    else setLeaving(true)
  }

  // A native listener: React's animation events depend on vendor detection.
  useEffect(() => {
    if (!leaving) return undefined
    const element = banner.current
    const folded = (event) => event.target === element && onGone()
    element.addEventListener('animationend', folded)
    return () => element.removeEventListener('animationend', folded)
  }, [leaving, onGone])

  const motion = leaving ? 'cover-leave' : appear ? 'cover-enter' : ''
  return (
    <div
      ref={banner}
      className={`group/cover relative h-[30vh] max-h-72 min-h-40 w-full overflow-hidden bg-stone-100 dark:bg-stone-800 ${motion}`}
    >
      {/* Keyed, so a new cover starts from its own loading state. */}
      <CoverImage key={cover} cover={cover} page={page} />
      {!readOnly && (
        <div
          className={`absolute right-4 bottom-3 flex gap-1.5 transition-opacity duration-[120ms] group-focus-within/cover:opacity-100 group-hover/cover:opacity-100 ${
            busy ? 'opacity-100' : 'opacity-0'
          }`}
        >
          <button
            ref={changeRef}
            type="button"
            disabled={!idle}
            onClick={() => pickCoverImage(onChoose)}
            className={coverButton}
          >
            {busy ? 'Changing cover…' : 'Change cover'}
          </button>
          <button type="button" disabled={!idle} onClick={remove} className={coverButton}>
            Remove cover
          </button>
        </div>
      )}
    </div>
  )
}

// The picture itself, faded in once decoded, or a note saying it can't be shown.
function CoverImage({ cover, page }) {
  const shown = typeof cover === 'string' && embedKind(cover) === 'image'
  const [image, setImage] = useState({ status: shown ? 'loading' : 'missing', url: null })

  useEffect(() => {
    if (!shown) return undefined
    let current = true
    describeAttachment(attachmentOf(page, cover)).then(
      ({ url }) => current && setImage({ status: 'loading', url }),
      () => current && setImage({ status: 'missing', url: null }),
    )
    return () => {
      current = false
    }
  }, [cover, page, shown])

  if (image.status === 'missing') {
    return (
      <p className="flex h-full items-center justify-center px-6 text-center text-sm text-stone-500 dark:text-stone-400">
        This cover image isn’t in the vault.
      </p>
    )
  }
  const loaded = image.status === 'loaded'
  return (
    <>
      {!loaded && (
        <div
          aria-hidden="true"
          data-cover-placeholder
          className="absolute inset-0 bg-stone-200/60 dark:bg-stone-700/50"
        />
      )}
      {image.url && (
        <img
          src={image.url}
          alt=""
          decoding="async"
          draggable={false}
          onLoad={() => setImage((current) => ({ ...current, status: 'loaded' }))}
          onError={() => setImage({ status: 'missing', url: null })}
          className={`h-full w-full object-cover transition-opacity duration-150 ease-out motion-reduce:transition-none ${
            loaded ? 'opacity-100' : 'opacity-0'
          }`}
        />
      )}
    </>
  )
}

const coverButton =
  'rounded-md bg-white/90 px-2.5 py-1 text-xs font-medium text-stone-700 shadow-sm transition-colors duration-[120ms] hover:bg-white focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:cursor-default disabled:opacity-70 dark:bg-stone-900/90 dark:text-stone-200 dark:hover:bg-stone-900'
