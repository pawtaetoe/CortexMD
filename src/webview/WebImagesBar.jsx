import { useEditorState } from '@tiptap/react'
import { useRef, useState } from 'react'
import { loadWebImages, webImageCounts } from '../editor/extensions/webImageView.js'
import { MUTED, QUIET_BUTTON } from './styles.js'

// Above the text of a page with images from other websites: Load images shows them until
// the page closes. Once pressed it keeps its height, so the text below doesn't move.
export function WebImagesBar({ editor }) {
  const { waiting, shown, failed } = useEditorState({
    editor,
    selector: ({ editor: current }) =>
      current ? webImageCounts(current.state) : { waiting: 0, shown: 0, failed: 0 },
  })
  const words = useRef(null)
  const [height, setHeight] = useState()
  if (waiting + shown === 0) return null
  return (
    <div
      style={{ minHeight: height }}
      className="mb-6 flex min-h-17 flex-wrap items-center justify-between gap-x-4 gap-y-2 rounded-lg border border-stone-200 bg-stone-50 px-4 py-2 text-sm dark:border-stone-800 dark:bg-stone-900"
    >
      <div className={`min-w-0 flex-1 basis-64 py-1 ${MUTED}`}>
        <p ref={words} tabIndex={-1} className="outline-none">
          {waiting > 0 ? waitingText(waiting, shown > 0) : SHOWN}
        </p>
        <p role="status">
          {failed > 0 && (failed === 1 ? '1 image didn’t load.' : `${failed} images didn’t load.`)}
        </p>
      </div>
      {waiting > 0 && (
        <button
          type="button"
          onClick={(event) => {
            setHeight(event.currentTarget.parentElement.offsetHeight)
            // The button goes, so the words that replace it take the focus and are read out.
            words.current.focus({ preventScroll: true })
            loadWebImages(editor)
          }}
          className={`${QUIET_BUTTON} shrink-0 border border-stone-300 dark:border-stone-700`}
        >
          Load images
        </button>
      )}
    </div>
  )
}

const SHOWN = 'Showing images from other websites until you close this page.'

function waitingText(count, more) {
  const images = `${count} ${more ? 'more ' : ''}${count === 1 ? 'image' : 'images'}`
  return `${images} from other websites. Loading ${count === 1 ? 'it' : 'them'} tells those websites that someone opened this page.`
}
