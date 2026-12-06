import { openModalViewer } from './modalViewer.js'

// Shows an image full screen (docs/03 §4); a click anywhere or Esc closes it.
export function openImageViewer(url, name) {
  const image = document.createElement('img')
  image.src = url
  image.alt = name
  image.draggable = false
  const { viewer, close } = openModalViewer('image-viewer', name, [image])
  viewer.addEventListener('click', close)
  return viewer
}
