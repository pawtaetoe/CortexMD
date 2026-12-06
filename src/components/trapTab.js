const FOCUSABLE = 'button:not([disabled]), [tabindex="0"]'

// Keeps Tab and Shift+Tab inside `container`, a modal dialog, wrapping at either end.
export function trapTab(event, container) {
  const stops = [...container.querySelectorAll(FOCUSABLE)]
  if (!stops.length) return
  const at = stops.indexOf(document.activeElement)
  const next = event.shiftKey
    ? at <= 0
      ? stops.length - 1
      : at - 1
    : at === stops.length - 1
      ? 0
      : at + 1
  event.preventDefault()
  stops[next].focus()
}
