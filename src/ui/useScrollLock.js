import { useEffect } from 'react'

// Overlays holding the lock, and the page's own inline styles from before the first.
let holders = 0
let saved = null

// Stops the page behind scrolling while the caller is mounted, for sheets and dialogs.
// - Locks `html` and `body`, which iOS Safari 16+ honours, and stops the page's bounce.
// - Pads `body` by the scrollbar's width, so the page doesn't shift sideways.
// - Counts holders: the page scrolls again only once the last one unmounts, with its
//   inline styles back exactly as they were.
export function useScrollLock() {
  useEffect(() => {
    if (holders === 0) lock()
    holders += 1
    return () => {
      holders -= 1
      if (holders === 0) unlock()
    }
  }, [])
}

function lock() {
  const { documentElement: html, body } = document
  saved = {
    htmlOverflow: html.style.overflow,
    htmlOverscroll: html.style.overscrollBehavior,
    bodyOverflow: body.style.overflow,
    bodyPadding: body.style.paddingRight,
  }
  // No width at all: nothing is laid out, so there is no scrollbar to measure.
  const scrollbar = html.clientWidth > 0 ? window.innerWidth - html.clientWidth : 0
  if (scrollbar > 0) {
    const padding = parseFloat(getComputedStyle(body).paddingRight) || 0
    body.style.paddingRight = `${padding + scrollbar}px`
  }
  html.style.overflow = 'hidden'
  html.style.overscrollBehavior = 'none'
  body.style.overflow = 'hidden'
}

function unlock() {
  const { documentElement: html, body } = document
  html.style.overflow = saved.htmlOverflow
  html.style.overscrollBehavior = saved.htmlOverscroll
  body.style.overflow = saved.bodyOverflow
  body.style.paddingRight = saved.bodyPadding
  saved = null
}
