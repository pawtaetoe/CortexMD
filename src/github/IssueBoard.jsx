import { useId, useMemo } from 'react'
import { PropertyMenu } from '../editor/components/PropertyMenu.jsx'
import { Board } from '../folders/Board.jsx'
import { issueNumber } from './github.js'
import { LabelPill, PendingPill, StatusPill, statusOptions } from './issuePills.jsx'

const NOUNS = ['issue', 'issues']

// A board of issues (docs/04 §3, Views): a project's items by Status, which a card moves
// between, or a repository's open issues by label, which only shows them.
// - `board`: as `githubBoard` gives it; `project`: the project shown, null by label.
// - `canMove`: this token may move the project's items.
// - `onMove(issue, status)`: queues the move ('' clears its Status).
export function IssueBoard({ board, project, canMove, onOpen, onMove }) {
  const { columns, columnOf } = useMemo(() => {
    const placed = new Map()
    const shown = board.columns.map((column) => {
      const value = column.name ?? ''
      for (const issue of column.issues) placed.set(issue.issue, value)
      return {
        value,
        heading: column.name ? (
          project ? (
            <StatusPill name={column.name} />
          ) : (
            <LabelPill name={column.name} />
          )
        ) : (
          <span className="text-stone-600 dark:text-stone-300">
            {project ? 'No status' : 'No label'}
          </span>
        ),
        items: column.issues,
      }
    })
    return { columns: shown, columnOf: (issue) => placed.get(issue.issue) ?? '' }
  }, [board, project])
  const options = useMemo(() => statusOptions(project?.status_options ?? []), [project])
  return (
    <Board
      columns={columns}
      itemKey={(issue) => issue.issue}
      columnOf={columnOf}
      readOnly={!project || !canMove}
      onOpen={(issue) => onOpen(issue.issue)}
      onMove={(issue, status) => onMove(issue, status)}
      nouns={NOUNS}
      cardTitle={(issue) => issue.title}
      renderCard={(issue, titleId) => (
        <>
          <span className="shrink-0 font-normal text-stone-500 tabular-nums dark:text-stone-400">
            {issueNumber(issue.issue)}
          </span>
          <span id={titleId} className="truncate">
            {issue.title}
          </span>
          {issue.pending && <PendingPill />}
        </>
      )}
      renderControls={(issue, { titleId, move }) => (
        <StatusControl
          value={columnOf(issue)}
          options={options}
          titleId={titleId}
          onChange={move}
        />
      )}
    />
  )
}

function StatusControl({ value, options, titleId, onChange }) {
  const statusId = useId()
  return (
    <div className="flex items-center text-xs">
      <span id={statusId} className="sr-only">
        Status
      </span>
      <PropertyMenu
        labelledBy={`${statusId} ${titleId}`}
        value={value}
        options={options}
        renderValue={(option) => <StatusPill name={option.label} />}
        onChange={onChange}
      />
    </div>
  )
}
