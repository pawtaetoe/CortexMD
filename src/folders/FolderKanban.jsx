import { useId, useMemo } from 'react'
import { STATUSES, StatusChip } from '../editor/components/PropertyBar.jsx'
import { PropertyMenu } from '../editor/components/PropertyMenu.jsx'
import { Board } from './Board.jsx'
import { boardColumns, statusOf } from './folderRows.js'

const NOUNS = ['page', 'pages']

// The pages inside a page as a board by `status` (docs/03 §4 item 3); a card's Status menu
// moves it too.
// - `onMove(note, status)`: sets the page's status ('' removes it).
export function FolderKanban({ notes, readOnly, onOpen, onMove }) {
  const columns = useMemo(
    () =>
      boardColumns(notes).map((column) => ({
        value: column.value,
        heading: column.value ? (
          <StatusChip option={column} />
        ) : (
          <span className="text-stone-600 dark:text-stone-300">{column.label}</span>
        ),
        items: column.notes,
      })),
    [notes],
  )
  return (
    <Board
      columns={columns}
      itemKey={(note) => note.path}
      columnOf={statusOf}
      readOnly={readOnly}
      onOpen={onOpen}
      onMove={onMove}
      nouns={NOUNS}
      cardTitle={(note) => note.title}
      renderCard={(note, titleId) => (
        <>
          {note.icon && <span aria-hidden="true">{note.icon}</span>}
          <span id={titleId} className="truncate">
            {note.title}
          </span>
        </>
      )}
      renderControls={(note, { titleId, move }) => (
        <StatusControl status={statusOf(note)} titleId={titleId} onChange={move} />
      )}
    />
  )
}

function StatusControl({ status, titleId, onChange }) {
  const statusId = useId()
  return (
    <div className="flex items-center text-xs">
      <span id={statusId} className="sr-only">
        Status
      </span>
      <PropertyMenu
        labelledBy={`${statusId} ${titleId}`}
        value={status}
        options={STATUSES}
        renderValue={(option) => <StatusChip option={option} />}
        onChange={onChange}
      />
    </div>
  )
}
