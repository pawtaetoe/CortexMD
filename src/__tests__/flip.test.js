// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { MAX_MOVED, measure, play } from '../flip.js'

let reduced, origin

// An element shown 10 px tall at `top`, `left` whose animations are recorded; hidden (no
// box) when `at` is null.
function box(top, left = 0) {
  const element = document.createElement('div')
  element.at = { top, left, height: 10 }
  element.getBoundingClientRect = () => element.at ?? { top: 0, left: 0, height: 0 }
  element.getClientRects = () => (element.at ? [element.at] : [])
  element.animate = vi.fn(() => ({ cancel: vi.fn() }))
  return element
}

beforeEach(() => {
  reduced = false
  window.matchMedia = vi.fn(() => ({ matches: reduced }))
  // Shows 1000 px of its content.
  origin = box(100, 10)
  Object.defineProperty(origin, 'clientHeight', { value: 1000 })
})

const slide = (element) => element.animate.mock.calls.at(-1)

// Moves `elements` (a Map) by `change(element)`, then plays, moving keys in `moved`.
function run(elements, change, moved = new Set()) {
  const before = measure(elements, origin)
  for (const element of elements.values()) change(element)
  play(before, elements, origin, moved)
}

describe('measure', () => {
  it('measures within the origin’s content, whatever its scroll', () => {
    const element = box(150, 30)
    const at = { x: 20, y: 50, height: 10 }
    expect(measure(new Map([['a', element]]), origin).get('a')).toEqual(at)
    origin.scrollTop = 40
    element.at = { top: 110, left: 30, height: 10 }
    expect(measure(new Map([['a', element]]), origin).get('a')).toEqual(at)
  })

  it('leaves out hidden elements', () => {
    const hidden = box(150)
    hidden.at = null
    expect(measure(new Map([['a', hidden]]), origin).has('a')).toBe(false)
  })
})

describe('play', () => {
  it('slides a moved element from its old place, by transform, ease-out', () => {
    const a = box(100)
    run(new Map([['a', a]]), (element) => (element.at = { top: 140, left: 12, height: 10 }))
    const [frames, options] = slide(a)
    expect(frames).toEqual([{ transform: 'translate(-12px, -40px)' }, { transform: 'none' }])
    expect(options).toEqual({ duration: 180, easing: 'ease-out' })
  })

  it('with reduced motion fades in what the user moved, and the rest jumps', () => {
    reduced = true
    const a = box(100)
    const b = box(110)
    const elements = new Map([
      ['a', a],
      ['b', b],
    ])
    run(
      elements,
      (element) => (element.at = { ...element.at, top: element === a ? 110 : 100 }),
      new Set(['b']),
    )
    const [frames, options] = slide(b)
    expect(frames).toEqual([{ opacity: 0 }, { opacity: 1 }])
    expect(options.duration).toBeLessThanOrEqual(150)
    expect(a.animate).not.toHaveBeenCalled()
  })

  it('leaves alone elements that stayed or are new', () => {
    const stayed = box(100)
    const before = measure(new Map([['stayed', stayed]]), origin)
    stayed.at = { top: 100.5, left: 0, height: 10 }
    const added = box(200)
    play(
      before,
      new Map([
        ['stayed', stayed],
        ['added', added],
      ]),
      origin,
      new Set(),
    )
    expect(stayed.animate).not.toHaveBeenCalled()
    expect(added.animate).not.toHaveBeenCalled()
  })

  it('leaves alone elements shown or hidden by the change', () => {
    const shown = box(100)
    shown.at = null
    run(new Map([['a', shown]]), (element) => (element.at = { top: 300, left: 0, height: 10 }))
    expect(shown.animate).not.toHaveBeenCalled()
    const hidden = box(100)
    run(new Map([['a', hidden]]), (element) => (element.at = null))
    expect(hidden.animate).not.toHaveBeenCalled()
  })

  it('leaves alone elements out of sight before and after', () => {
    // The origin's content shows from 0 to 1000 px; a row 10 px tall.
    const slid = (from, to) => {
      const a = box(100 + from)
      run(new Map([['a', a]]), (element) => (element.at = { ...element.at, top: 100 + to }))
      return a.animate.mock.calls.length
    }
    expect(slid(-20, -10)).toBe(0)
    expect(slid(-20, -9)).toBe(1)
    expect(slid(1000, 1010)).toBe(0)
    expect(slid(999, 1010)).toBe(1)
  })

  it('slides up to the batch limit in sight, and nothing past it', () => {
    const moved = (count, offscreen = 0) => {
      const elements = new Map(
        Array.from({ length: count + offscreen }, (_, index) => [
          index,
          box(index < count ? 100 + index : 2000 + index),
        ]),
      )
      run(elements, (element) => (element.at = { ...element.at, top: element.at.top + 30 }))
      return [...elements.values()].filter((element) => element.animate.mock.calls.length).length
    }
    expect(moved(MAX_MOVED)).toBe(MAX_MOVED)
    expect(moved(MAX_MOVED + 1)).toBe(0)
    expect(moved(MAX_MOVED, 10)).toBe(MAX_MOVED)
  })

  it('fades in added elements that show, whatever the motion setting', () => {
    for (const setting of [false, true]) {
      reduced = setting
      const shown = box(100)
      const hidden = box(100)
      hidden.at = null
      const below = box(1200)
      const added = new Map([
        ['shown', shown],
        ['hidden', hidden],
        ['below', below],
      ])
      play(new Map(), new Map(), origin, new Set(), added)
      expect(slide(shown)).toEqual([[{ opacity: 0 }, { opacity: 1 }], expect.anything()])
      expect(hidden.animate).not.toHaveBeenCalled()
      expect(below.animate).not.toHaveBeenCalled()
    }
  })

  it('counts added elements in sight toward the batch limit', () => {
    const added = (count) => {
      const elements = Array.from({ length: count }, (_, index) => [index, box(100 + index)])
      const moved = box(100)
      const before = measure(new Map([['moved', moved]]), origin)
      moved.at = { top: 140, left: 0, height: 10 }
      play(before, new Map([['moved', moved]]), origin, new Set(), new Map(elements))
      return moved.animate.mock.calls.length
    }
    expect(added(MAX_MOVED - 1)).toBe(1)
    expect(added(MAX_MOVED)).toBe(0)
  })

  it('cancels a running slide and starts from where it shows', () => {
    const a = box(100)
    const first = { cancel: vi.fn() }
    a.animate.mockReturnValueOnce(first)
    const to = (top) => (element) => (element.at = { top, left: 0, height: 10 })
    run(new Map([['a', a]]), to(200))
    // Halfway, it shows at 150; it moves back to 100.
    to(150)(a)
    run(new Map([['a', a]]), to(100))
    expect(first.cancel).toHaveBeenCalledOnce()
    expect(slide(a)[0][0]).toEqual({ transform: 'translate(0px, 50px)' })
  })

  it('does nothing without the Web Animations API', () => {
    const a = box(100)
    const before = measure(new Map([['a', a]]), origin)
    delete a.animate
    a.at = { top: 300, left: 0, height: 10 }
    expect(() => play(before, new Map([['a', a]]), origin, new Set())).not.toThrow()
  })
})

describe('play with added elements', () => {
  // Plays with `elements` (a list) added and nothing moved.
  const fadeIn = (elements) =>
    play(new Map(), new Map(), origin, new Set(), new Map(elements.map((e, i) => [i, e])))

  it('fades them in by opacity, ease-out, with reduced motion too', () => {
    reduced = true
    const a = box(100)
    fadeIn([a])
    const [frames, options] = slide(a)
    expect(frames).toEqual([{ opacity: 0 }, { opacity: 1 }])
    expect(options).toEqual({ duration: 120, easing: 'ease-out' })
  })

  it('fades up to the batch limit in sight, and nothing past it', () => {
    const faded = (count, offscreen = 0) => {
      const elements = Array.from({ length: count + offscreen }, (_, index) =>
        box(index < count ? 100 + index : 2000 + index),
      )
      fadeIn(elements)
      return elements.filter((element) => element.animate.mock.calls.length).length
    }
    expect(faded(MAX_MOVED)).toBe(MAX_MOVED)
    expect(faded(MAX_MOVED + 1)).toBe(0)
    expect(faded(MAX_MOVED, 10)).toBe(MAX_MOVED)
  })

  it('cancels a running slide first', () => {
    const a = box(100)
    const first = { cancel: vi.fn() }
    a.animate.mockReturnValueOnce(first)
    run(new Map([['a', a]]), (element) => (element.at = { top: 200, left: 0, height: 10 }))
    fadeIn([a])
    expect(first.cancel).toHaveBeenCalledOnce()
  })

  it('does nothing without the Web Animations API', () => {
    const a = box(100)
    delete a.animate
    expect(() => fadeIn([a])).not.toThrow()
  })
})
