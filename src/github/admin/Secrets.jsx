import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { SegmentedControl } from '../../ui/SegmentedControl.jsx'
import {
  deleteSecret,
  deleteVariable,
  environments,
  secrets,
  setSecret,
  setVariable,
  variables,
} from '../admin.js'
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

const KINDS = [
  { id: 'actions', label: 'Actions' },
  { id: 'dependabot', label: 'Dependabot' },
]

// Actions secrets and variables, for the repository or one of its environments, and
// Dependabot secrets. Secrets show by name only; a value is typed into a masked field, sent
// once and cleared, never shown or copied.
export function Secrets({ repo, confirm }) {
  const [kind, setKind] = useState('actions')
  // The environment, or null for the repository's own.
  const [environment, setEnvironment] = useState(null)
  const scope = { kind, environment: kind === 'actions' ? environment : null }
  const where = scope.environment ? `the ${scope.environment} environment` : repo
  const envs = useAdminData(`environments:${repo}`, () => environments(repo))
  const scopeKey = `${repo}:${kind}:${scope.environment ?? ''}`
  const names = useAdminData(`secrets:${scopeKey}`, () => secrets(repo, scope))
  const vars = useAdminData(`variables:${scopeKey}`, () =>
    kind === 'actions' ? variables(repo, scope.environment) : Promise.resolve([]),
  )
  const { busy, note, run, say } = useAdminAction()

  const removeSecret = (secret) =>
    confirm({
      title: `Delete the secret ${secret.name}?`,
      effect: `Workflows in ${where} that use ${secret.name} stop getting it. Its value can’t be read back.`,
      confirmLabel: 'Delete secret',
      onConfirm: async () => {
        await deleteSecret(repo, scope, secret.name)
        say(`Deleted ${secret.name}.`)
        names.reload()
      },
    })
  const removeVariable = (variable) =>
    confirm({
      title: `Delete the variable ${variable.name}?`,
      effect: `Workflows in ${where} that use ${variable.name} stop getting it.`,
      confirmLabel: 'Delete variable',
      onConfirm: async () => {
        await deleteVariable(repo, scope.environment, variable.name)
        say(`Deleted ${variable.name}.`)
        vars.reload()
      },
    })

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <SegmentedControl label="Secrets for" options={KINDS} value={kind} onChange={setKind} />
        {kind === 'actions' && (
          <Loaded ready={envs.ready} retry={envs.retry} what="the environments" rows={1}>
            {(list) => (
              <select
                aria-label="Where"
                value={environment ?? ''}
                onChange={(event) => setEnvironment(event.target.value || null)}
                className={`${field} w-auto`}
              >
                <option value="">Repository</option>
                {list.map((name) => (
                  <option key={name} value={name}>
                    Environment: {name}
                  </option>
                ))}
              </select>
            )}
          </Loaded>
        )}
      </div>
      <Loaded ready={names.ready} retry={names.retry} what="the secrets">
        {(list) =>
          list.length === 0 ? (
            <Empty>No secrets in {where} yet.</Empty>
          ) : (
            <ul aria-label="Secrets" className={rowList}>
              {list.map((secret) => (
                <li key={secret.name} className={row}>
                  <span className="min-w-0 flex-1 truncate font-mono text-xs">{secret.name}</span>
                  <span className={muted}>Updated {formatWhen(secret.updatedAt)}</span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => removeSecret(secret)}
                    className={smallButton}
                  >
                    Delete…
                  </button>
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
      <SecretForm
        key={scopeKey}
        busy={busy}
        onSave={(name, value) =>
          run(async () => {
            await setSecret(repo, scope, name, value)
            names.reload()
          }, `Saved the secret ${name}.`)
        }
      />
      {kind === 'actions' && (
        <>
          <h3 className="pt-2 text-sm font-semibold">Variables</h3>
          <Loaded ready={vars.ready} retry={vars.retry} what="the variables">
            {(list) =>
              list.length === 0 ? (
                <Empty>No variables in {where} yet.</Empty>
              ) : (
                <ul aria-label="Variables" className={rowList}>
                  {list.map((variable) => (
                    <li key={variable.name} className={row}>
                      <span className="min-w-0 flex-1 truncate">
                        <span className="font-mono text-xs">{variable.name}</span>
                        <span className={`${muted} ml-2`}>{variable.value}</span>
                      </span>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => removeVariable(variable)}
                        className={smallButton}
                      >
                        Delete…
                      </button>
                    </li>
                  ))}
                </ul>
              )
            }
          </Loaded>
          <VariableForm
            key={scopeKey}
            busy={busy}
            onSave={(name, value) =>
              run(async () => {
                await setVariable(repo, scope.environment, name, value)
                vars.reload()
              }, `Saved the variable ${name}.`)
            }
          />
        </>
      )}
      <ActionNote note={note} />
    </div>
  )
}

// A secret's name and masked value; the value leaves the page as soon as it's sent.
function SecretForm({ busy, onSave }) {
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const submit = async (event) => {
    event.preventDefault()
    if (!name.trim() || !value) return
    const sending = onSave(name.trim(), value)
    setValue('')
    if (await sending) setName('')
  }
  return (
    <form onSubmit={submit} className="space-y-1">
      <p className={caption}>Add or update a secret</p>
      <span className="flex flex-wrap gap-2">
        <input
          aria-label="Secret name"
          placeholder="NAME"
          value={name}
          onChange={(event) => setName(event.target.value.toUpperCase())}
          spellCheck={false}
          autoCapitalize="characters"
          autoComplete="off"
          className={`${field} min-w-0 flex-1 font-mono`}
        />
        <input
          type="password"
          aria-label="Secret value"
          placeholder="Value"
          value={value}
          onChange={(event) => setValue(event.target.value)}
          autoComplete="new-password"
          spellCheck={false}
          className={`${field} min-w-0 flex-1`}
        />
        <button type="submit" disabled={busy || !name.trim() || !value} className={smallButton}>
          Save secret
        </button>
      </span>
    </form>
  )
}

function VariableForm({ busy, onSave }) {
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const submit = async (event) => {
    event.preventDefault()
    if (!name.trim()) return
    if (await onSave(name.trim(), value)) {
      setName('')
      setValue('')
    }
  }
  return (
    <form onSubmit={submit} className="space-y-1">
      <p className={caption}>Add or update a variable</p>
      <span className="flex flex-wrap gap-2">
        <input
          aria-label="Variable name"
          placeholder="NAME"
          value={name}
          onChange={(event) => setName(event.target.value.toUpperCase())}
          spellCheck={false}
          autoCapitalize="characters"
          autoComplete="off"
          className={`${field} min-w-0 flex-1 font-mono`}
        />
        <input
          aria-label="Variable value"
          placeholder="Value"
          value={value}
          onChange={(event) => setValue(event.target.value)}
          spellCheck={false}
          autoComplete="off"
          className={`${field} min-w-0 flex-1`}
        />
        <button type="submit" disabled={busy || !name.trim()} className={smallButton}>
          Save variable
        </button>
      </span>
    </form>
  )
}
