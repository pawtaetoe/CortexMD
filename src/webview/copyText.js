// Whether `text` reached the clipboard: the Clipboard API, else the older copy command, which
// still works where the API is missing, as on plain HTTP.
export async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text)
    return true
  } catch {
    return copyBySelection(text)
  }
}

function copyBySelection(text) {
  const field = document.createElement('textarea')
  field.value = text
  field.setAttribute('readonly', '')
  field.className = 'fixed top-0 left-0 opacity-0'
  const focused = document.activeElement
  document.body.appendChild(field)
  field.select()
  try {
    return document.execCommand?.('copy') === true
  } catch {
    return false
  } finally {
    field.remove()
    focused?.focus?.()
  }
}
