import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { addHook, deleteHook, deliveries, hooks, pingHook, redeliver } from '../admin.js'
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

// Webhooks: each with its events and last answer, Ping, Delete and its recent deliveries,
// and adding one.
export function Webhooks({ repo }) {
  const data = useAdminData(`hooks:${repo}`, () => hooks(repo))
  const { busy, note, run } = useAdminAction()
  // The webhook whose deliveries show, by id.
  const [viewing, setViewing] = useState(null)

  return (
    <div className="space-y-4">
      <Loaded ready={data.ready} retry={data.retry} what="the webhooks">
        {(list) =>
          list.length === 0 ? (
            <Empty>No webhooks yet.</Empty>
          ) : (
            <ul aria-label="Webhooks" className={rowList}>
              {list.map((hook) => (
                <li key={hook.id} className="px-3 py-2">
                  <div className={`${row} px-0 py-0`}>
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-medium">{hook.url}</span>
                      <span className={`${muted} block truncate`}>
                        {hook.active ? 'Active' : 'Inactive'} · {hook.events.join(', ')}
                        {hook.lastStatus ? ` · Last answer: ${hook.lastStatus}` : ''}
                      </span>
                    </span>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => run(() => pingHook(repo, hook.id), `Pinged ${hook.url}.`)}
                      className={smallButton}
                    >
                      Ping
                    </button>
                    <button
                      type="button"
                      aria-expanded={viewing === hook.id}
                      onClick={() => setViewing(viewing === hook.id ? null : hook.id)}
                      className={smallButton}
                    >
                      Deliveries
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() =>
                        run(async () => {
                          await deleteHook(repo, hook.id)
                          data.reload()
                        }, `Deleted the webhook to ${hook.url}.`)
                      }
                      className={smallButton}
                    >
                      Delete
                    </button>
                  </div>
                  {viewing === hook.id && (
                    <Deliveries
                      repo={repo}
                      hook={hook}
                      busy={busy}
                      onRedeliver={(delivery) =>
                        run(
                          () => redeliver(repo, hook.id, delivery.id),
                          `Sent the ${delivery.event} delivery again.`,
                        )
                      }
                    />
                  )}
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
      <HookForm
        busy={busy}
        onAdd={(url, contentType, secret, events) =>
          run(async () => {
            await addHook(repo, url, contentType, secret, events)
            data.reload()
          }, `Added the webhook to ${url}.`)
        }
      />
      <ActionNote note={note} />
    </div>
  )
}

// A webhook's newest deliveries, each with Redeliver.
function Deliveries({ repo, hook, busy, onRedeliver }) {
  const data = useAdminData(`deliveries:${repo}:${hook.id}`, () => deliveries(repo, hook.id))
  return (
    <div className="mt-2">
      <Loaded ready={data.ready} retry={data.retry} what="the deliveries" rows={2}>
        {(list) =>
          list.length === 0 ? (
            <Empty>Nothing was delivered yet.</Empty>
          ) : (
            <ul aria-label={`Deliveries to ${hook.url}`} className="space-y-1">
              {list.map((delivery) => (
                <li key={delivery.id} className="flex flex-wrap items-center gap-2 text-sm">
                  <span className="min-w-0 flex-1 truncate">
                    {delivery.event}
                    <span className={`${muted} ml-2`}>
                      {delivery.statusCode ? `Answered ${delivery.statusCode}` : 'No answer'} ·{' '}
                      {formatWhen(delivery.deliveredAt)}
                      {delivery.redelivery ? ' · Redelivery' : ''}
                    </span>
                  </span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => onRedeliver(delivery)}
                    className={smallButton}
                  >
                    Redeliver
                  </button>
                </li>
              ))}
            </ul>
          )
        }
      </Loaded>
    </div>
  )
}

// A new webhook's address, format, optional secret (masked, cleared once sent) and events.
function HookForm({ busy, onAdd }) {
  const [url, setUrl] = useState('')
  const [contentType, setContentType] = useState('json')
  const [secret, setSecret] = useState('')
  const [events, setEvents] = useState('push')
  const submit = async (event) => {
    event.preventDefault()
    const list = events.split(/[\s,]+/).filter(Boolean)
    if (!url.trim() || !list.length) return
    const sending = onAdd(url.trim(), contentType, secret || null, list)
    setSecret('')
    if (await sending) setUrl('')
  }
  return (
    <form onSubmit={submit} className="space-y-2">
      <p className={caption}>Add a webhook</p>
      <input
        type="url"
        inputMode="url"
        aria-label="Payload URL"
        placeholder="https://example.com/hook"
        value={url}
        onChange={(event) => setUrl(event.target.value)}
        spellCheck={false}
        autoCapitalize="off"
        className={field}
      />
      <span className="flex flex-wrap gap-2">
        <select
          aria-label="Content type"
          value={contentType}
          onChange={(event) => setContentType(event.target.value)}
          className={`${field} w-auto`}
        >
          <option value="json">JSON</option>
          <option value="form">Form</option>
        </select>
        <input
          type="password"
          aria-label="Secret (optional)"
          placeholder="Secret (optional)"
          value={secret}
          onChange={(event) => setSecret(event.target.value)}
          autoComplete="new-password"
          spellCheck={false}
          className={`${field} min-w-0 flex-1`}
        />
      </span>
      <input
        aria-label="Events, separated by commas"
        placeholder="push, pull_request"
        value={events}
        onChange={(event) => setEvents(event.target.value)}
        spellCheck={false}
        autoCapitalize="off"
        className={field}
      />
      <p className={muted}>Needs the admin token’s admin:repo_hook scope.</p>
      <button
        type="submit"
        disabled={busy || !url.trim() || !events.trim()}
        className={smallButton}
      >
        Add webhook
      </button>
    </form>
  )
}
