import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { protectDefault, ruleset, rulesets, setEnforcement } from '../admin.js'
import {
  ActionNote,
  Empty,
  Loaded,
  caption,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from './AdminSection.jsx'

const ENFORCEMENTS = [
  { id: 'active', label: 'Active' },
  { id: 'evaluate', label: 'Evaluate only' },
  { id: 'disabled', label: 'Disabled' },
]

// Branch rulesets: each with its enforcement and rules on demand, and the Protect default
// branch template.
export function Rulesets({ repo, confirm }) {
  const data = useAdminData(`rulesets:${repo}`, () => rulesets(repo))
  const { busy, note, run, say } = useAdminAction()
  // The ruleset whose rules show, by id.
  const [viewing, setViewing] = useState(null)

  const shown = (id, enforcement) =>
    data.setData((list) => list.map((each) => (each.id === id ? { ...each, enforcement } : each)))
  const enforce = (set, enforcement) => {
    const label = ENFORCEMENTS.find((each) => each.id === enforcement).label
    if (enforcement !== 'disabled') {
      run(async () => {
        await setEnforcement(repo, set.id, enforcement)
        shown(set.id, enforcement)
      }, `${set.name} is now ${label.toLowerCase()}.`)
      return
    }
    confirm({
      title: `Disable the ruleset ${set.name}?`,
      effect: `Its rules stop applying to ${set.target === 'tag' ? 'tags' : 'branches'} in ${repo} until it’s turned back on.`,
      confirmLabel: 'Disable',
      onConfirm: async () => {
        await setEnforcement(repo, set.id, 'disabled')
        shown(set.id, 'disabled')
        say(`Disabled ${set.name}.`)
      },
    })
  }

  return (
    <div className="space-y-4">
      <Loaded ready={data.ready} retry={data.retry} what="the rulesets">
        {(list) =>
          list.length === 0 ? (
            <Empty>No rulesets yet. Protect the default branch below to start one.</Empty>
          ) : (
            <ul aria-label="Rulesets" className={rowList}>
              {list.map((set) => (
                <li key={set.id} className="px-3 py-2">
                  <div className={`${row} px-0 py-0`}>
                    <span className="min-w-0 flex-1 truncate font-medium">
                      {set.name}
                      <span className={`${muted} ml-2`}>
                        {set.target === 'tag' ? 'Tags' : 'Branches'}
                      </span>
                    </span>
                    <select
                      aria-label={`Enforcement of ${set.name}`}
                      value={set.enforcement}
                      disabled={busy}
                      onChange={(event) => enforce(set, event.target.value)}
                      className={`${field} w-auto`}
                    >
                      {ENFORCEMENTS.map((each) => (
                        <option key={each.id} value={each.id}>
                          {each.label}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      aria-expanded={viewing === set.id}
                      onClick={() => setViewing(viewing === set.id ? null : set.id)}
                      className={smallButton}
                    >
                      {viewing === set.id ? 'Hide rules' : 'View rules'}
                    </button>
                  </div>
                  {viewing === set.id && <Rules repo={repo} id={set.id} />}
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
      <ProtectDefault
        busy={busy}
        onCreate={(requirePullRequest, blockForcePush) =>
          run(async () => {
            await protectDefault(repo, requirePullRequest, blockForcePush)
            data.reload()
          }, 'Added the ruleset “Protect default branch”.')
        }
      />
      <ActionNote note={note} />
    </div>
  )
}

// A ruleset's conditions and rules, as GitHub gives them.
function Rules({ repo, id }) {
  const data = useAdminData(`ruleset:${repo}:${id}`, () => ruleset(repo, id))
  return (
    <div className="mt-2">
      <Loaded ready={data.ready} retry={data.retry} what="the rules" rows={2}>
        {(set) =>
          set.rules.length === 0 ? (
            <Empty>This ruleset has no rules.</Empty>
          ) : (
            <ul aria-label={`Rules of ${set.name}`} className="space-y-1">
              {set.rules.map((rule, index) => (
                <li key={index} className="text-sm">
                  {rule.type.replaceAll('_', ' ')}
                  {rule.parameters && (
                    <pre className="mt-1 overflow-x-auto rounded-md bg-stone-50 p-2 text-xs dark:bg-stone-900">
                      {JSON.stringify(rule.parameters, null, 2)}
                    </pre>
                  )}
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
    </div>
  )
}

function ProtectDefault({ busy, onCreate }) {
  const [requirePullRequest, setRequirePullRequest] = useState(true)
  const [blockForcePush, setBlockForcePush] = useState(true)
  return (
    <form
      className="space-y-1"
      onSubmit={(event) => {
        event.preventDefault()
        onCreate(requirePullRequest, blockForcePush)
      }}
    >
      <p className={caption}>Protect the default branch</p>
      <label className="flex min-h-8 items-center gap-2 text-sm pointer-coarse:min-h-11">
        <input
          type="checkbox"
          checked={requirePullRequest}
          onChange={(event) => setRequirePullRequest(event.target.checked)}
          className="size-4 accent-indigo-600"
        />
        Require a pull request before merging
      </label>
      <label className="flex min-h-8 items-center gap-2 text-sm pointer-coarse:min-h-11">
        <input
          type="checkbox"
          checked={blockForcePush}
          onChange={(event) => setBlockForcePush(event.target.checked)}
          className="size-4 accent-indigo-600"
        />
        Block force pushes
      </label>
      <button
        type="submit"
        disabled={busy || (!requirePullRequest && !blockForcePush)}
        className={smallButton}
      >
        Add ruleset
      </button>
    </form>
  )
}
