import { isPlainClick } from '../tabs/openIntent.js'
import { hashFor } from './pageAddress.js'

// A link to a page of the shared tree: a plain click opens it in place through `onOpen(path)`;
// Ctrl/⌘, Shift or a middle-click, and "Copy link address", get the browser's own handling.
export function PageLink({ path, onOpen, children, ...rest }) {
  return (
    <a
      {...rest}
      href={hashFor(path)}
      onClick={(event) => {
        if (!isPlainClick(event)) return
        event.preventDefault()
        onOpen(path)
      }}
    >
      {children}
    </a>
  )
}
