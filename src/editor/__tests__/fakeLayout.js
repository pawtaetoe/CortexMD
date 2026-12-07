import { afterEach, beforeEach, vi } from 'vitest'

// Lays out the page for motion tests: each element shows `height(element)` px tall (10 unless
// set) below the one before it, so order is place, in a box showing all of them, and its
// animations are recorded. Set `reduced` to prefer reduced motion; `animated(kind)` lists the
// text of each element given a 'transform' or 'opacity' animation (any when left out), sorted.
export function fakeLayout() {
  const proto = HTMLElement.prototype
  const { animate, getBoundingClientRect, getClientRects } = proto
  const layout = {
    reduced: false,
    height: () => 10,
    animated: (kind) =>
      proto.animate.mock.calls
        .map(([frames], index) => [frames[0], proto.animate.mock.contexts[index]])
        .filter(([frame]) => !kind || kind in frame)
        .map(([, element]) => element.textContent)
        .sort(),
  }

  beforeEach(() => {
    layout.reduced = false
    layout.height = () => 10
    window.matchMedia = vi.fn(() => ({ matches: layout.reduced }))
    proto.animate = vi.fn(() => ({ cancel() {} }))
    proto.getBoundingClientRect = function () {
      const all = [...document.querySelectorAll('*')]
      const top = all
        .slice(0, all.indexOf(this))
        .reduce((sum, element) => sum + layout.height(element), 0)
      return { top, left: 0, height: layout.height(this) }
    }
    proto.getClientRects = function () {
      return [this.getBoundingClientRect()]
    }
    Object.defineProperty(proto, 'clientHeight', { configurable: true, get: () => 10000 })
  })

  afterEach(() => {
    proto.animate = animate
    proto.getBoundingClientRect = getBoundingClientRect
    proto.getClientRects = getClientRects
    delete proto.clientHeight
  })

  return layout
}
