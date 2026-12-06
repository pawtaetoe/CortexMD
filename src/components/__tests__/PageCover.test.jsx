// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { coverFileProblem } from '../coverImage.js'
import { PageCover } from '../PageCover.jsx'
import { PropertyBar } from '../PropertyBar.jsx'

const describeAttachment = vi.fn()
vi.mock('../../vault.js', () => ({ describeAttachment: (src) => describeAttachment(src) }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, picked, reducedMotion

async function render(element) {
  await act(async () => root.render(createElement(StrictMode, null, element)))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  describeAttachment.mockReset().mockResolvedValue({ url: 'asset://cover.png', size: 10 })
  reducedMotion = false
  window.matchMedia = vi.fn(() => ({ matches: reducedMotion }))
  // The system picker: records each one-off input and what it accepts.
  picked = []
  vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(function () {
    if (this.type === 'file') picked.push(this)
  })
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.restoreAllMocks()
})

const button = (text) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent.includes(text))

// Chooses `file` in the picker the last click opened.
function choose(file) {
  const input = picked.at(-1)
  Object.defineProperty(input, 'files', { value: [file] })
  input.dispatchEvent(new Event('change'))
}

const image = (name, type, size = 10) => {
  const file = new File(['x'], name, { type })
  Object.defineProperty(file, 'size', { value: size })
  return file
}

describe('coverFileProblem', () => {
  it('takes the image types the vault takes, up to 100 MB', () => {
    expect(coverFileProblem(image('a.png', 'image/png'))).toBeNull()
    expect(coverFileProblem(image('a.svg', 'image/svg+xml'))).toBeNull()
    expect(coverFileProblem(image('a.jpg', ''))).toBeNull()
    expect(coverFileProblem(image('a.heic', 'image/heic'))).toMatch(/isn’t a PNG/)
    expect(coverFileProblem(image('a.pdf', ''))).toMatch(/isn’t a PNG/)
    expect(coverFileProblem(image('a.png', 'image/png', 100 * 1024 * 1024 + 1))).toMatch(
      /over 100 MB/,
    )
  })
})

describe('PageCover', () => {
  it('holds its space while loading, then fades the image in', async () => {
    await render(createElement(PageCover, { cover: 'abc.png', onChoose: vi.fn() }))
    expect(describeAttachment).toHaveBeenCalledWith('abc.png')
    const img = container.querySelector('img')
    expect(img.getAttribute('alt')).toBe('')
    expect(img.className).toContain('opacity-0')
    expect(container.querySelector('.animate-pulse, [class*="animate-pulse"]')).not.toBeNull()

    act(() => img.dispatchEvent(new Event('load')))
    expect(img.className).toContain('opacity-100')
    expect(container.querySelector('[class*="animate-pulse"]')).toBeNull()
  })

  it('says when the image is gone, a value is not an image, or it cannot be shown', async () => {
    describeAttachment.mockRejectedValue({ code: 'NOT_FOUND' })
    await render(createElement(PageCover, { cover: 'gone.png' }))
    expect(container.textContent).toContain('This cover image isn’t in the vault.')

    describeAttachment.mockReset()
    await render(createElement(PageCover, { cover: 'report.pdf' }))
    expect(describeAttachment).not.toHaveBeenCalled()
    expect(container.textContent).toContain('isn’t in the vault')

    describeAttachment.mockResolvedValue({ url: 'asset://broken.png', size: 1 })
    await render(createElement(PageCover, { cover: 'broken.png' }))
    act(() => container.querySelector('img').dispatchEvent(new Event('error')))
    expect(container.querySelector('img')).toBeNull()
    expect(button('Remove cover')).toBeDefined()
  })

  it('changes the cover to a picked image, or removes it', async () => {
    const onChoose = vi.fn()
    const onRemove = vi.fn()
    const onGone = vi.fn()
    const changeRef = { current: null }
    await render(
      createElement(PageCover, { cover: 'abc.png', changeRef, onChoose, onRemove, onGone }),
    )
    expect(changeRef.current).toBe(button('Change cover'))
    act(() => button('Change cover').click())
    expect(picked.at(-1).accept).toBe('image/png,image/jpeg,image/gif,image/webp,image/svg+xml')
    const file = image('beach.jpg', 'image/jpeg')
    choose(file)
    expect(onChoose).toHaveBeenCalledWith(file)

    // The removal counts at the click; the banner then folds away before it goes.
    act(() => button('Remove cover').click())
    expect(onRemove).toHaveBeenCalledOnce()
    const banner = container.firstElementChild
    expect(banner.classList.contains('cover-leave')).toBe(true)
    expect(button('Change cover').disabled).toBe(true)
    act(() =>
      container.querySelector('img').dispatchEvent(new Event('animationend', { bubbles: true })),
    )
    expect(onGone).not.toHaveBeenCalled()
    act(() => banner.dispatchEvent(new Event('animationend', { bubbles: true })))
    expect(onGone).toHaveBeenCalledOnce()
  })

  it('removes at once with reduced motion', async () => {
    reducedMotion = true
    const onRemove = vi.fn()
    const onGone = vi.fn()
    await render(
      createElement(PageCover, { cover: 'abc.png', onChoose: vi.fn(), onRemove, onGone }),
    )
    act(() => button('Remove cover').click())
    expect(onRemove).toHaveBeenCalledOnce()
    expect(onGone).toHaveBeenCalledOnce()
    expect(container.firstElementChild.classList.contains('cover-leave')).toBe(false)
  })

  it('grows in only when just added, and waits for the note to take changes', async () => {
    await render(createElement(PageCover, { cover: 'abc.png', onChoose: vi.fn() }))
    expect(container.firstElementChild.classList.contains('cover-enter')).toBe(false)
    await render(createElement(PageCover, { cover: 'abc.png', appear: true, onChoose: vi.fn() }))
    expect(container.firstElementChild.classList.contains('cover-enter')).toBe(true)

    await render(createElement(PageCover, { cover: 'abc.png', onChoose: null }))
    expect(button('Change cover').disabled).toBe(true)
    expect(button('Remove cover').disabled).toBe(true)
    expect(button('Remove cover').parentElement.className).toContain('opacity-0')
  })

  it('keeps its controls showing and still while busy', async () => {
    await render(createElement(PageCover, { cover: 'abc.png', busy: true, onChoose: vi.fn() }))
    expect(button('Changing cover…').disabled).toBe(true)
    expect(button('Remove cover').disabled).toBe(true)
    expect(button('Remove cover').parentElement.className).toContain('opacity-100')
  })
})

describe('Add cover', () => {
  const bar = (properties, props = {}) =>
    createElement(PropertyBar, {
      properties,
      fallbackTitle: 'Plan',
      titleRef: { current: null },
      onChange: () => {},
      onSubmitTitle: () => {},
      ...props,
    })

  it('picks an image for a note without a cover', async () => {
    const onAddCover = vi.fn()
    await render(bar({ title: 'Plan' }, { onAddCover }))
    act(() => button('Add cover').click())
    const file = image('beach.png', 'image/png')
    choose(file)
    expect(onAddCover).toHaveBeenCalledWith(file)
  })

  it('is gone once there is a cover, and waits while one is added or the note loads', async () => {
    await render(bar({ title: 'Plan', cover: 'abc.png' }, { onAddCover: vi.fn() }))
    expect(button('Add cover')).toBeUndefined()

    await render(bar({ title: 'Plan' }, { onAddCover: vi.fn(), coverBusy: true }))
    expect(button('Adding cover…').disabled).toBe(true)
    expect(button('Adding cover…').getAttribute('aria-busy')).toBe('true')

    await render(bar({ title: 'Plan' }, { onAddCover: null }))
    expect(button('Add cover').disabled).toBe(true)
  })
})
