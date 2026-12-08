import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { cancelRun, dispatch, rerunFailed, runs, workflows } from '../admin.js'
import {
  ActionNote,
  Empty,
  Loaded,
  caption,
  formatWhen,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from './AdminSection.jsx'

// What a run's status reads as, with its dot; the words always show, so colour is never alone.
function runState({ status, conclusion }) {
  if (status !== 'completed') {
    return { label: status === 'queued' ? 'Queued' : 'In progress', dot: 'bg-amber-500' }
  }
  if (conclusion === 'success') return { label: 'Succeeded', dot: 'bg-emerald-500' }
  if (conclusion === 'failure' || conclusion === 'timed_out') {
    const label = conclusion === 'failure' ? 'Failed' : 'Timed out'
    return { label, dot: 'bg-red-500', failed: true }
  }
  if (conclusion === 'cancelled') return { label: 'Cancelled', dot: 'bg-stone-400' }
  return { label: conclusion ? conclusion.replaceAll('_', ' ') : 'Done', dot: 'bg-stone-400' }
}

// A run's name, which GitHub sometimes leaves out.
const runName = (each) => each.name ?? `Run ${each.id}`

// Workflow runs newest first, with re-running failed jobs and cancelling, and Run workflow
// for those started by hand.
export function Actions({ repo }) {
  const data = useAdminData(`runs:${repo}`, async () => ({ ...(await runs(repo, 1)), page: 1 }))
  const { busy, note, run } = useAdminAction()

  const more = () =>
    run(async () => {
      const page = data.ready.data.page + 1
      const next = await runs(repo, page)
      data.setData((current) => ({ runs: [...current.runs, ...next.runs], more: next.more, page }))
    })

  return (
    <div className="space-y-4">
      <Loaded ready={data.ready} retry={data.retry} what="the workflow runs">
        {({ runs: list, more: hasMore }) =>
          list.length === 0 ? (
            <Empty>No workflow runs yet.</Empty>
          ) : (
            <>
              <ul aria-label="Workflow runs" className={rowList}>
                {list.map((each) => {
                  const state = runState(each)
                  return (
                    <li key={each.id} className={row}>
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-medium">{runName(each)}</span>
                        <span className={`${muted} block truncate`}>
                          {[each.branch, each.event, formatWhen(each.createdAt)]
                            .filter(Boolean)
                            .join(' · ')}
                        </span>
                      </span>
                      <span className="flex items-center gap-1.5 text-xs">
                        <span aria-hidden="true" className={`size-2 rounded-full ${state.dot}`} />
                        {state.label}
                      </span>
                      {state.failed && (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() =>
                            run(
                              async () => {
                                await rerunFailed(repo, each.id)
                                data.reload()
                              },
                              `Re-running the failed jobs of ${runName(each)}.`,
                            )
                          }
                          className={smallButton}
                        >
                          Re-run failed
                        </button>
                      )}
                      {each.status !== 'completed' && (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() =>
                            run(
                              async () => {
                                await cancelRun(repo, each.id)
                                data.reload()
                              },
                              `Cancelling ${runName(each)}.`,
                            )
                          }
                          className={smallButton}
                        >
                          Cancel
                        </button>
                      )}
                    </li>
                  )
                })}
              </ul>
              {hasMore && (
                <button type="button" disabled={busy} onClick={more} className={smallButton}>
                  Show more runs
                </button>
              )}
            </>
          )
        }
      </Loaded>
      <RunWorkflow
        repo={repo}
        busy={busy}
        onRun={(workflow, ref, inputs) =>
          run(async () => {
            await dispatch(repo, workflow.id, ref, inputs)
            data.reload()
          }, `Started ${workflow.name} on ${ref}.`)
        }
      />
      <ActionNote note={note} />
    </div>
  )
}

// Picks a workflow started by hand and fills its inputs, as its file declares them.
function RunWorkflow({ repo, busy, onRun }) {
  const data = useAdminData(`workflows:${repo}`, () => workflows(repo))
  return (
    <div className="space-y-1">
      <p className={caption}>Run a workflow</p>
      <Loaded ready={data.ready} retry={data.retry} what="the workflows" rows={1}>
        {(list) => {
          const manual = list.filter((each) => each.dispatchable)
          return manual.length === 0 ? (
            <Empty>No workflow here can be started by hand (workflow_dispatch).</Empty>
          ) : (
            <DispatchForm workflows={manual} busy={busy} onRun={onRun} />
          )
        }}
      </Loaded>
    </div>
  )
}

function DispatchForm({ workflows: list, busy, onRun }) {
  // The option values are the ids as text.
  const [id, setId] = useState(String(list[0].id))
  const workflow = list.find((each) => String(each.id) === id) ?? list[0]
  return (
    <div className="space-y-2">
      <select
        aria-label="Workflow"
        value={String(workflow.id)}
        onChange={(event) => setId(event.target.value)}
        className={field}
      >
        {list.map((each) => (
          <option key={each.id} value={each.id}>
            {each.name}
          </option>
        ))}
      </select>
      <InputsForm key={workflow.id} workflow={workflow} busy={busy} onRun={onRun} />
    </div>
  )
}

function InputsForm({ workflow, busy, onRun }) {
  const [ref, setRef] = useState('')
  const [values, setValues] = useState(() =>
    Object.fromEntries(
      workflow.inputs.map((input) => [
        input.name,
        input.default ?? (input.type === 'choice' ? (input.options?.[0] ?? '') : ''),
      ]),
    ),
  )
  const missing = workflow.inputs.some(
    (input) => input.required && input.type !== 'boolean' && !String(values[input.name]).trim(),
  )
  const set = (name, value) => setValues((current) => ({ ...current, [name]: value }))
  const submit = (event) => {
    event.preventDefault()
    if (!ref.trim() || missing) return
    const inputs = Object.fromEntries(
      Object.entries(values).map(([name, value]) => [name, String(value)]),
    )
    onRun(workflow, ref.trim(), inputs)
  }
  return (
    <form onSubmit={submit} className="space-y-2">
      <label className={caption}>
        Branch or tag
        <input
          value={ref}
          onChange={(event) => setRef(event.target.value)}
          placeholder="main"
          spellCheck={false}
          autoCapitalize="off"
          className={`${field} mt-1`}
        />
      </label>
      {workflow.inputs.map((input) => (
        <WorkflowInput
          key={input.name}
          input={input}
          value={values[input.name]}
          onChange={(value) => set(input.name, value)}
        />
      ))}
      <button type="submit" disabled={busy || !ref.trim() || missing} className={smallButton}>
        Run workflow
      </button>
    </form>
  )
}

// One `workflow_dispatch` input, as the control its type calls for.
function WorkflowInput({ input, value, onChange }) {
  const label = `${input.description || input.name}${input.required ? ' (required)' : ''}`
  if (input.type === 'boolean') {
    return (
      <label className="flex min-h-8 items-center gap-2 text-sm pointer-coarse:min-h-11">
        <input
          type="checkbox"
          checked={String(value) === 'true'}
          onChange={(event) => onChange(event.target.checked ? 'true' : 'false')}
          className="size-4 accent-indigo-600"
        />
        {label}
      </label>
    )
  }
  return (
    <label className={caption}>
      {label}
      {input.type === 'choice' ? (
        <select
          value={value}
          onChange={(event) => onChange(event.target.value)}
          className={`${field} mt-1`}
        >
          {(input.options ?? []).map((option) => (
            <option key={option}>{option}</option>
          ))}
        </select>
      ) : (
        <input
          type={input.type === 'number' ? 'number' : 'text'}
          inputMode={input.type === 'number' ? 'decimal' : undefined}
          value={value}
          required={input.required}
          onChange={(event) => onChange(event.target.value)}
          spellCheck={false}
          className={`${field} mt-1`}
        />
      )}
    </label>
  )
}
