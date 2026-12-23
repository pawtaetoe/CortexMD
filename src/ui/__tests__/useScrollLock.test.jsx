// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { useScrollLock } from '../useScrollLock.js'

function Overlay() {
  useScrollLock()
  return null
}

// Mounts one overlay in its own root, returning its unmount.
function open() {
  const root = createRoot(document.body.appendChild(document.createElement('div')))
  act(() => root.render(<Overlay />))
  return () => act(() => root.unmount())
}

const html = document.documentElement
const body = document.body
const look = () => ({
  html: html.style.overflow,
  bounce: html.style.overscrollBehavior,
  body: body.style.overflow,
  padding: body.style.paddingRight,
})

beforeEach(() => {
  html.removeAttribute('style')
  body.removeAttribute('style')
})

afterEach(() => {
  delete html.clientWidth
  document.body.replaceChildren()
})

describe('useScrollLock', () => {
  it('locks the page while mounted and puts its own styles back after', () => {
    html.style.overflow = 'auto'
    body.style.overflow = 'scroll'
    body.style.paddingRight = '4px'
    const close = open()
    expect(look()).toEqual({ html: 'hidden', bounce: 'none', body: 'hidden', padding: '4px' })
    close()
    expect(look()).toEqual({ html: 'auto', bounce: '', body: 'scroll', padding: '4px' })
  })

  it('stays locked until the last of two overlays closes', () => {
    const closeFirst = open()
    const closeSecond = open()
    closeFirst()
    expect(look().body).toBe('hidden')
    closeSecond()
    expect(look()).toEqual({ html: '', bounce: '', body: '', padding: '' })
  })

  it('restores the styles from before the first overlay, when they close in order', () => {
    body.style.overflow = 'scroll'
    const closeFirst = open()
    const closeSecond = open()
    closeSecond()
    closeFirst()
    expect(look().body).toBe('scroll')
  })

  it('locks again after all closed', () => {
    open()()
    const close = open()
    expect(look().body).toBe('hidden')
    close()
    expect(look().body).toBe('')
  })

  it('pads the body by the scrollbar it hides, on top of its own padding', () => {
    // A 15px scrollbar: the viewport is 1024px wide, the page 1009px.
    Object.defineProperty(html, 'clientWidth', { value: 1009, configurable: true })
    body.style.paddingRight = '4px'
    const close = open()
    expect(look().padding).toBe('19px')
    close()
    expect(look().padding).toBe('4px')
  })

  it('adds no padding when there is no scrollbar', () => {
    Object.defineProperty(html, 'clientWidth', { value: window.innerWidth, configurable: true })
    const close = open()
    expect(look().padding).toBe('')
    close()
  })
})
