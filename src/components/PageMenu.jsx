import { useEffect, useState } from 'react'
import { pageInfo } from '../vault.js'
import { BlockMenu } from './BlockMenu.jsx'

// What a page's ⋯ menu offers, in groups (Notion's page menu, for a Markdown vault).
export const PAGE_ACTIONS = [
  [
    { id: 'copy-path', label: 'Copy file path' },
    { id: 'copy-contents', label: 'Copy page contents' },
  ],
  [
    { id: 'duplicate', label: 'Duplicate' },
    { id: 'rename', label: 'Rename' },
    { id: 'sub-page', label: 'Add sub-page' },
    { id: 'move', label: 'Move to…' },
  ],
  [
    { id: 'history', label: 'Version history' },
    { id: 'reveal', label: 'Show in file manager' },
  ],
  [{ id: 'bin', label: 'Move to Bin' }],
]

const EDITED = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// The ⋯ menu of the page at `path`, from the sidebar or the page itself; ends with when it
// was last edited and its length.
// - `anchor`, `opener`, `onClose(returnFocus)`: as for BlockMenu.
// - `onRun(id)`: runs one of PAGE_ACTIONS; the caller closes the menu.
export function PageMenu({ path, anchor, opener, onRun, onClose }) {
  const [info, setInfo] = useState(null)
  useEffect(() => {
    let current = true
    pageInfo(path).then(
      (found) => current && setInfo(found),
      // Without it the menu simply has no footer.
      () => {},
    )
    return () => {
      current = false
    }
  }, [path])
  const footer = info && (
    <>
      <p>Last edited {EDITED.format(new Date(info.modified * 1000))}</p>
      <p>
        {info.words} {info.words === 1 ? 'word' : 'words'}
      </p>
    </>
  )
  return (
    <BlockMenu
      label="Page options"
      groups={PAGE_ACTIONS.map((items) => ({ items }))}
      anchor={anchor}
      opener={opener}
      footer={footer}
      onRun={onRun}
      onClose={onClose}
    />
  )
}
