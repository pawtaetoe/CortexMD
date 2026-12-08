import { useState } from 'react'
import {
  ActionNote,
  Empty,
  Loaded,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from '../github/admin/AdminSection.jsx'
import { SettingsSection } from '../panels/SettingsSection.jsx'
import { field, smallButton } from '../panels/settingsControls.js'
import { ConfirmSheet } from '../ui/ConfirmSheet.jsx'
import { copyText } from '../ui/clipboard.js'
import { agentTokens, createAgentToken, revokeAgentToken, whenText } from './account.js'

// Settings → Agent tokens (docs/06 §4): tokens agents use to reach the server as this user,
// each revocable; a new one's secret shows once, with Copy.
export function AgentTokenSettings() {
  const data = useAdminData('agent-tokens', agentTokens)
  const { busy, note, run, say } = useAdminAction()
  const [sheet, setSheet] = useState(null)
  const [name, setName] = useState('')
  // `{ name, token }` just made, until Done.
  const [made, setMade] = useState(null)

  const create = async (event) => {
    event.preventDefault()
    if (!name.trim()) return
    const done = await run(async () => setMade(await createAgentToken(name)))
    if (done) {
      setName('')
      data.reload()
    }
  }
  const revoke = (token) =>
    setSheet({
      title: `Revoke ${token.name}?`,
      effect: `Agents using ${token.name} lose access to the server at once. Create a new token to give it back.`,
      confirmLabel: 'Revoke',
      onConfirm: async () => {
        await revokeAgentToken(token.id)
        say(`Revoked ${token.name}.`)
        data.reload()
      },
    })

  return (
    <SettingsSection
      id="agent-tokens-heading"
      title="Agent tokens"
      description="Let agents such as Claude Code reach your notes on the server, acting as you."
    >
      <Loaded ready={data.ready} retry={data.retry} what="your agent tokens" rows={2}>
        {(list) =>
          list.length === 0 ? (
            <Empty>No agent tokens yet. Create one for each agent below.</Empty>
          ) : (
            <ul aria-label="Agent tokens" className={rowList}>
              {list.map((token) => (
                <li key={token.id} className={row}>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{token.name}</span>
                    <span className={`${muted} block`}>
                      Created {whenText(token.createdAt)} ·{' '}
                      {token.lastUsedAt ? `Last used ${whenText(token.lastUsedAt)}` : 'Never used'}
                    </span>
                  </span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => revoke(token)}
                    className={smallButton}
                  >
                    Revoke…
                  </button>
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
      {made ? (
        <div className="fade-enter space-y-2 rounded-lg border border-stone-200 px-3 py-3 dark:border-stone-700">
          <p className="text-xs text-stone-600 dark:text-stone-300">
            The token for {made.name}. Copy it now: it isn’t shown again.
          </p>
          <p className="font-mono text-sm break-all select-all">{made.token}</p>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() =>
                copyText(made.token).then(
                  () => say('Copied the token.'),
                  () => say('Couldn’t copy. Select the token and copy it.'),
                )
              }
              className={smallButton}
            >
              Copy token
            </button>
            <button type="button" onClick={() => setMade(null)} className={smallButton}>
              Done
            </button>
          </div>
        </div>
      ) : (
        <form onSubmit={create} className="flex items-end gap-2">
          <label className="min-w-0 flex-1 space-y-1 text-xs text-stone-600 dark:text-stone-300">
            <span className="block">New token’s name</span>
            <input
              value={name}
              placeholder="Claude Code on my laptop"
              autoComplete="off"
              onChange={(event) => setName(event.target.value)}
              className={field}
            />
          </label>
          <button type="submit" disabled={busy || !name.trim()} className={smallButton}>
            Create
          </button>
        </form>
      )}
      <ActionNote note={note} />
      {sheet && <ConfirmSheet {...sheet} onClose={() => setSheet(null)} />}
    </SettingsSection>
  )
}
