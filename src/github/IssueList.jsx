import { useId, useMemo, useState } from 'react'
import { VirtualTable, cellBox } from '../folders/VirtualTable.jsx'
import { issueNumber } from './github.js'
import { LabelPill, PendingPill, StatePill } from './issuePills.jsx'

const UPDATED = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' })
const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true })

const COLUMNS = [
  { key: 'title', label: 'Title', wide: true },
  { key: 'state', label: 'State' },
  { key: 'labels', label: 'Labels' },
  { key: 'assignees', label: 'Assignees' },
  { key: 'updated', label: 'Updated' },
]

// A repository's issues as a table (docs/04 §3, Views), newest first until a header sorts.
// - `issues`: as `githubIssues` gives them; `onOpen(issue)` opens one's detail.
export function IssueList({ issues, onOpen }) {
  const [sort, setSort] = useState({ key: 'updated', dir: -1 })
  const rows = useMemo(() => sortIssues(issues, sort), [issues, sort])
  const headerId = useId()
  const headers = COLUMNS.map((column) => ({ ...column, id: `${headerId}-${column.key}` }))
  const sortBy = (key) =>
    setSort((current) => ({ key, dir: current.key === key ? -current.dir : 1 }))
  return (
    <VirtualTable
      rows={rows}
      rowKey={(row) => row.issue}
      headers={headers}
      sort={sort}
      onSort={sortBy}
      renderRow={(row, { index, height }) => (
        <tr aria-rowindex={index + 2} style={{ height }}>
          <th scope="row" className={`${cellBox} ${rowLine} font-normal`}>
            <button
              type="button"
              data-issue={row.issue}
              onClick={() => onOpen(row.issue)}
              className="flex w-full min-w-0 items-center gap-1.5 rounded-md px-2 py-1 text-left font-medium transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
            >
              <span className="shrink-0 font-normal text-stone-500 tabular-nums dark:text-stone-400">
                {issueNumber(row.issue)}
              </span>
              <span className="truncate">{row.title}</span>
              {row.pending && <PendingPill />}
            </button>
          </th>
          <td className={`${cellBox} ${rowLine} px-2`}>
            <StatePill state={row.state} />
          </td>
          <td className={`${cellBox} ${rowLine} px-2`}>
            <span className="flex gap-1">
              {row.labels.map((label) => (
                <LabelPill key={label} name={label} />
              ))}
            </span>
          </td>
          <td className={`${cellBox} ${rowLine} px-2 text-stone-600 dark:text-stone-300`}>
            {row.assignees.map((login) => `@${login}`).join(', ')}
          </td>
          <td className={`${cellBox} ${rowLine} px-2 text-stone-500 dark:text-stone-400`}>
            {UPDATED.format(new Date(row.updated_at))}
          </td>
        </tr>
      )}
    />
  )
}

const rowLine = 'border-b border-stone-100 dark:border-stone-800'

// `issues` by `sort.key` and `sort.dir`, newest first among equals.
export function sortIssues(issues, { key, dir }) {
  const text = {
    title: (issue) => issue.title,
    state: (issue) => issue.state,
    labels: (issue) => issue.labels.join(', '),
    assignees: (issue) => issue.assignees.join(', '),
    updated: (issue) => issue.updated_at,
  }[key]
  const newest = (a, b) => b.updated_at.localeCompare(a.updated_at)
  return [...issues].sort((a, b) => dir * collator.compare(text(a), text(b)) || newest(a, b))
}
