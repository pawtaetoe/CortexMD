// After the next render, runs `focus()` if focus fell to the page because the control
// holding it went away; focus the person moved elsewhere stays put.
export function refocus(focus) {
  requestAnimationFrame(() => {
    const lost = !document.activeElement || document.activeElement === document.body
    if (lost) focus()
  })
}
