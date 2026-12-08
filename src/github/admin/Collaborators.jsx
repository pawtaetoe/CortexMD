import { useState } from 'react'
import { field, smallButton } from '../../panels/settingsControls.js'
import { AddToPeersOffer, PeerPicks, isPeerLogin, usePeers } from '../../peers/PeerPicks.jsx'
import {
  cancelInvitation,
  collaborators,
  invitations,
  invite,
  removeCollaborator,
  setRole,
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

const ROLES = [
  { id: 'read', label: 'Read' },
  { id: 'triage', label: 'Triage' },
  { id: 'write', label: 'Write' },
  { id: 'maintain', label: 'Maintain' },
  { id: 'admin', label: 'Admin' },
]

// People with access and their roles, pending invitations, and inviting someone, picked
// from Peers or typed.
export function Collaborators({ repo, confirm }) {
  const data = useAdminData(`collaborators:${repo}`, async () => {
    const [people, invited] = await Promise.all([collaborators(repo), invitations(repo)])
    return { people, invited }
  })
  const { busy, note, run, say } = useAdminAction()
  const [login, setLogin] = useState('')
  const [role, setRoleChoice] = useState('write')
  const { peers, reload: reloadPeers } = usePeers()
  // A username typed by hand and invited, offered for Peers.
  const [offer, setOffer] = useState(null)
  const shown = data.ready?.data
  const taken = [
    ...(shown?.people ?? []).map((person) => person.login),
    ...(shown?.invited ?? []).flatMap((each) => (each.login ? [each.login] : [])),
  ]

  const sendInvite = async (event) => {
    event.preventDefault()
    const name = login.trim()
    if (!name) return
    if (await run(() => invite(repo, name, role), `Invited ${name}.`)) {
      setLogin('')
      setOffer(isPeerLogin(peers, name) ? null : name)
      data.reload()
    }
  }
  const remove = (person) =>
    confirm({
      title: `Remove ${person.login} from ${repo}?`,
      effect: `${person.login} loses access to ${repo} at once. Inviting them again gives it back.`,
      confirmLabel: 'Remove',
      onConfirm: async () => {
        await removeCollaborator(repo, person.login)
        say(`Removed ${person.login}.`)
        data.reload()
      },
    })

  return (
    <div className="space-y-3">
      <Loaded ready={data.ready} retry={data.retry} what="the collaborators">
        {({ people, invited }) => (
          <>
            {people.length === 0 ? (
              <Empty>Only you have access. Invite someone below.</Empty>
            ) : (
              <ul aria-label="Collaborators" className={rowList}>
                {people.map((person) => (
                  <li key={person.login} className={row}>
                    <span className="min-w-0 flex-1 truncate font-medium">{person.login}</span>
                    <RoleSelect
                      label={`Role of ${person.login}`}
                      value={person.role}
                      disabled={busy}
                      onChange={(next) =>
                        run(async () => {
                          await setRole(repo, person.login, next)
                          data.setData((current) => ({
                            ...current,
                            people: current.people.map((each) =>
                              each.login === person.login ? { ...each, role: next } : each,
                            ),
                          }))
                        }, `${person.login} now has ${next} access.`)
                      }
                    />
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => remove(person)}
                      className={smallButton}
                    >
                      Remove…
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {invited.length > 0 && (
              <ul aria-label="Pending invitations" className={rowList}>
                {invited.map((each) => (
                  <li key={each.id} className={row}>
                    <span className="min-w-0 flex-1 truncate">
                      {each.login ?? 'An email invitation'}
                      <span className={`${muted} ml-2`}>
                        Invited as {each.role}, {formatWhen(each.createdAt)}
                      </span>
                    </span>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() =>
                        run(
                          async () => {
                            await cancelInvitation(repo, each.id)
                            data.reload()
                          },
                          `Cancelled the invitation to ${each.login ?? 'that email'}.`,
                        )
                      }
                      className={smallButton}
                    >
                      Cancel invitation
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </Loaded>
      <form onSubmit={sendInvite} className="space-y-1">
        <label className={caption} htmlFor={`${repo}-invite`}>
          Invite by GitHub username
        </label>
        <span className="flex flex-wrap gap-2">
          <input
            id={`${repo}-invite`}
            value={login}
            onChange={(event) => setLogin(event.target.value)}
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            className={`${field} min-w-0 flex-1`}
          />
          <RoleSelect label="Role to invite with" value={role} onChange={setRoleChoice} />
          <button type="submit" disabled={busy || !login.trim()} className={smallButton}>
            Invite
          </button>
        </span>
      </form>
      <PeerPicks
        peers={peers}
        taken={taken}
        disabled={busy}
        onPick={setLogin}
        onChanged={reloadPeers}
      />
      {offer && (
        <AddToPeersOffer
          login={offer}
          onDone={(text) => {
            setOffer(null)
            if (text) {
              say(text)
              reloadPeers()
            }
          }}
        />
      )}
      <ActionNote note={note} />
    </div>
  )
}

function RoleSelect({ label, value, disabled, onChange }) {
  return (
    <select
      aria-label={label}
      value={value}
      disabled={disabled}
      onChange={(event) => onChange(event.target.value)}
      className={`${field} w-auto`}
    >
      {/* An organisation's custom role shows as it is, so the menu never misstates it. */}
      {!ROLES.some((each) => each.id === value) && <option value={value}>{value}</option>}
      {ROLES.map((each) => (
        <option key={each.id} value={each.id}>
          {each.label}
        </option>
      ))}
    </select>
  )
}
