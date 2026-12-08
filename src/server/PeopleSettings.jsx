import { useState } from 'react'
import {
  ActionNote,
  Loaded,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from '../github/admin/AdminSection.jsx'
import { SettingsSection } from '../panels/SettingsSection.jsx'
import { field, smallButton } from '../panels/settingsControls.js'
import { accentBadge, badge } from '../ui/badge.js'
import { ConfirmSheet } from '../ui/ConfirmSheet.jsx'
import { copyText } from '../ui/clipboard.js'
import { invitePerson, people, promotePerson, reinvitePerson, removePerson } from './account.js'

// Settings → People, for the server's admin (docs/06 §3): everyone on the server with Guest
// and Invite pending badges, inviting someone by name and email (emailed, or a link to copy
// and send), a new invite for someone who lost their devices, making a guest a full user,
// and removing someone.
// - `self`: the admin's own user, who can't be removed here.
// - `canEmail`: the server sends invites by email; else each gives a link to send.
export function PeopleSettings({ self, canEmail }) {
  const data = useAdminData('people', people)
  const { busy, note, run, say } = useAdminAction()
  const [sheet, setSheet] = useState(null)
  const [entry, setEntry] = useState({ name: '', email: '' })
  // `{ name, email, link, emailed }` for the last invite, until Done.
  const [invite, setInvite] = useState(null)

  const sendInvite = async (event) => {
    event.preventDefault()
    const { name, email } = entry
    const done = await run(async () => {
      const made = await invitePerson(name, email)
      setInvite({ ...made, name: name.trim(), email: email.trim() })
    })
    if (done) {
      setEntry({ name: '', email: '' })
      data.reload()
    }
  }
  const reinvite = (person) =>
    run(async () => {
      const made = await reinvitePerson(person.user)
      setInvite({ ...made, name: person.name, email: person.email })
      data.reload()
    })
  const promote = (person) =>
    run(async () => {
      await promotePerson(person.user)
      data.reload()
    }, `${person.name} is now a full user, with a personal vault.`)
  const remove = (person) =>
    setSheet({
      title: `Remove ${person.name} from the server?`,
      effect: `${person.name} (${person.email}) is signed out everywhere: every device and agent token of theirs stops working, and their Peers are deleted. Inviting them again makes a new account.`,
      confirmLabel: 'Remove',
      typeToConfirm: person.name,
      onConfirm: async () => {
        await removePerson(person.user)
        say(`Removed ${person.name}.`)
        data.reload()
      },
    })

  return (
    <SettingsSection
      id="people-heading"
      title="People"
      description="Everyone with an account on your server. Only you, the admin, see this."
    >
      <Loaded ready={data.ready} retry={data.retry} what="the people on the server" rows={2}>
        {(list) => (
          <ul aria-label="People" className={rowList}>
            {list.map((person) => (
              <li key={person.user} className={row}>
                <span className="min-w-0 flex-1">
                  <span className="flex flex-wrap items-center gap-2">
                    <span className="truncate font-medium">{person.name}</span>
                    {person.admin && <span className={badge}>Admin</span>}
                    {person.guest && <span className={badge}>Guest</span>}
                    {person.invitePending && <span className={accentBadge}>Invite pending</span>}
                  </span>
                  <span className={`${muted} block break-all`}>
                    {person.email} · {devicesText(person.devices)}
                  </span>
                </span>
                {person.user !== self && (
                  <span className="flex flex-wrap gap-2">
                    {person.guest && (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => promote(person)}
                        className={smallButton}
                      >
                        Make full user
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => reinvite(person)}
                      className={smallButton}
                    >
                      Send new invite
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => remove(person)}
                      className={smallButton}
                    >
                      Remove…
                    </button>
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}
      </Loaded>
      {invite ? (
        <InviteMade invite={invite} onSay={say} onDone={() => setInvite(null)} />
      ) : (
        <form onSubmit={sendInvite} className="grid gap-2 sm:grid-cols-[1fr_1fr_auto]">
          <label className={label}>
            <span className="block">Name</span>
            <input
              value={entry.name}
              autoComplete="off"
              onChange={(event) => setEntry({ ...entry, name: event.target.value })}
              className={field}
            />
          </label>
          <label className={label}>
            <span className="block">Email</span>
            <input
              type="email"
              value={entry.email}
              autoComplete="off"
              onChange={(event) => setEntry({ ...entry, email: event.target.value })}
              className={field}
            />
          </label>
          <span className="flex items-end">
            <button
              type="submit"
              disabled={busy || !entry.name.trim() || !entry.email.trim()}
              className={smallButton}
            >
              Invite
            </button>
          </span>
          {!canEmail && (
            <p className={`${muted} sm:col-span-3`}>
              This server can’t send email, so you get an invite link to send yourself.
            </p>
          )}
        </form>
      )}
      <ActionNote note={note} />
      {sheet && <ConfirmSheet {...sheet} onClose={() => setSheet(null)} />}
    </SettingsSection>
  )
}

// What an invite did: sent by email, or the link to send; Copy link either way.
// - `invite`: `{ name, email, link, emailed }`; `onSay(text)`: the line saying what happened.
export function InviteMade({ invite, onSay, onDone }) {
  return (
    <div className="fade-enter space-y-2 rounded-lg border border-stone-200 px-3 py-3 dark:border-stone-700">
      <p role="status" className="text-sm">
        {invite.emailed
          ? `Invite sent to ${invite.email}.`
          : `Send this link to ${invite.name}. It works once, for 7 days.`}
      </p>
      {!invite.emailed && (
        <p className="font-mono text-xs break-all text-stone-600 select-all dark:text-stone-300">
          {invite.link}
        </p>
      )}
      <div className="flex gap-2">
        <button
          type="button"
          onClick={() =>
            copyText(invite.link).then(
              () => onSay('Copied the invite link.'),
              () => onSay('Couldn’t copy. Select the link and copy it.'),
            )
          }
          className={smallButton}
        >
          Copy link
        </button>
        <button type="button" onClick={onDone} className={smallButton}>
          Done
        </button>
      </div>
    </div>
  )
}

const devicesText = (count) =>
  count === 0 ? 'No devices yet' : count === 1 ? '1 device' : `${count} devices`

const label = 'block min-w-0 space-y-1 text-xs text-stone-600 dark:text-stone-300'
