// Copies `text`, a string or a promise of one. WebKit only writes the clipboard during the
// click, so the write starts at once with the text still to come.
export async function copyText(text) {
  if (typeof ClipboardItem === 'function') {
    const blob = Promise.resolve(text).then((value) => new Blob([value], { type: 'text/plain' }))
    await navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob })])
  } else {
    await navigator.clipboard.writeText(await text)
  }
}
