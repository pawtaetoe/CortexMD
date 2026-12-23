// The side, in pixels, of the space a diagram keeps for an image that isn't shown.
const EMPTY_SIDE_PX = 100

let drawing = 0
let pageImage = null

// Runs `draw`, a Mermaid render. Mermaid gives up on a diagram when an image it names can't
// be shown, as the page's policy makes of every one from another website; meanwhile such an
// image counts as an empty square instead, so the rest of the diagram is drawn.
export async function withoutMissingImages(draw) {
  if (drawing === 0) {
    pageImage = globalThis.Image
    globalThis.Image = function DiagramImage() {
      return emptyWhenMissing(new pageImage())
    }
  }
  drawing += 1
  try {
    return await draw()
  } finally {
    drawing -= 1
    if (drawing === 0) globalThis.Image = pageImage
  }
}

function emptyWhenMissing(image) {
  const decode = image.decode.bind(image)
  image.decode = () => decode().catch(() => {})
  for (const side of ['naturalWidth', 'naturalHeight']) {
    const get = () => Reflect.get(HTMLImageElement.prototype, side, image) || EMPTY_SIDE_PX
    Object.defineProperty(image, side, { get })
  }
  return image
}
