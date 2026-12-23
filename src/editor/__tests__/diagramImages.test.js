// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest'
import { withoutMissingImages } from '../diagramImages.js'

const pageImage = globalThis.Image

beforeEach(() => {
  // jsdom has no `decode`; a blocked image refuses it.
  HTMLImageElement.prototype.decode = vi.fn(async () => {
    throw new Error('The source image cannot be decoded.')
  })
})

it('an image that can’t be shown counts as an empty square while a diagram is drawn', async () => {
  const size = await withoutMissingImages(async () => {
    const image = new Image()
    await image.decode()
    return [image.naturalWidth, image.naturalHeight]
  })
  expect(size).toEqual([100, 100])
  expect(globalThis.Image).toBe(pageImage)
})

it('the page’s own images come back once every diagram is drawn, or failed to be', async () => {
  let finish
  const slow = withoutMissingImages(() => new Promise((resolve) => (finish = resolve)))
  await expect(
    withoutMissingImages(async () => {
      throw new Error('Parse error')
    }),
  ).rejects.toThrow('Parse error')
  expect(globalThis.Image).not.toBe(pageImage)
  finish()
  await slow
  expect(globalThis.Image).toBe(pageImage)
})
