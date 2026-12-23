const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), [tabindex="0"]'

// Keeps Tab and Shift+Tab inside `container`, a modal dialog, wrapping at either end.
// Steps into or out of an input are left to the browser, so a time field's parts each get
// their stop.
export function trapTab(event, container) {
  const stops = [...container.querySelectorAll(FOCUSABLE)]
  if (!stops.length) return
  const at = stops.indexOf(document.activeElement)
  const wraps = event.shiftKey ? at <= 0 : at === stops.length - 1
  const next = wraps ? (event.shiftKey ? stops.length - 1 : 0) : at + (event.shiftKey ? -1 : 1)
  const isInput = (element) => element?.tagName === 'INPUT'
  if (!wraps && (isInput(stops[at]) || isInput(stops[next]))) return
  event.preventDefault()
  stops[next].focus()
}
