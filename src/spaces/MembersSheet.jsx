import { useEffect, useId, useRef, useState } from 'react'
import {
  ActionNote,
  Loaded,
  muted,
  row,
  rowList,
  useAdminAction,
  useAdminData,
} from '../github/admin/AdminSection.jsx'
import { usePeers } from '../peers/PeerPicks.jsx'
import { people } from '../server/account.js'
import { InviteMade } from '../server/PeopleSettings.jsx'
import { accentBadge, badge } from '../ui/badge.js'
import { ConfirmSheet, sheetField } from '../ui/ConfirmSheet.jsx'
import { isComposing } from '../ui/keys.js'
import { trapTab } from '../ui/trapTab.js'
import { addSpaceMember, removeSpaceMember, setSpaceRole, spaceMembers } from '../vault/spaces.js'
import { MEMBER_ROLES, ROLE_LABELS } from './spaceRoles.js'

// How many people the add field suggests at once.
const SUGGESTED = 6
const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/

// People to suggest for `text` in the add field, best first: Peers (docs/06 §11), then the
// server's people (`people`, only an admin has them), matching by name or email, without
// those already `members`. Each is `{ key, name, email, user }`, `user` null for a peer with
// no account here.
export function memberSuggestions(text, peers, people, members) {
  const needle = text.trim().toLowerCase()
  const taken = new Set(members.flatMap((member) => [member.user, member.email?.toLowerCase()]))
  const seen = new Set()
  const matches = (person) =>
    !needle ||
    person.name.toLowerCase().includes(needle) ||
    person.email.toLowerCase().includes(needle)
  const fresh = (person) => {
    const email = person.email.toLowerCase()
    if (seen.has(email) || taken.has(email) || (person.user && taken.has(person.user))) return false
    seen.add(email)
    return true
  }
  return [
    ...peers.map((peer) => ({ key: `peer:${peer.id}`, ...pick(peer) })),
    ...people.map((person) => ({ key: `user:${person.user}`, ...pick(person) })),
  ]
    .filter((person) => matches(person) && fresh(person))
    .slice(0, SUGGESTED)
}

const pick = ({ name, email, user }) => ({ name, email, user: user ?? null })

// A space's members (docs/06 §2), from its ⋯ menu: a bottom sheet on a phone, a dialog
// otherwise. Everyone sees who is in it; its owner changes roles, removes members, and adds
// people, suggesting Peers first, then the server's people; an email with no account gets a
// guest account and an invite, shown as Settings → People shows one.
// - `space`: as vault/spaces.js `listSpaces` gives it; `self`: this user's id.
// - `admin`: this user is the server's admin, so its people can be suggested.
// - `onChanged()`: the members changed, so the spaces list (its counts) is read again.
export function MembersSheet({ space, self, admin, onChanged, onClose }) {
  const data = useAdminData(`members:${space.slug}`, () => spaceMembers(space.slug))
  const { busy, note, run, say } = useAdminAction()
  const manages = space.role === 'owner' && !space.archived
  const [confirm, setConfirm] = useState(null)
  const panel = useRef(null)
  const [returnTo] = useState(() => document.activeElement)
  const id = useId()

  useEffect(() => {
    panel.current?.focus()
  }, [])
  const close = () => {
    onClose()
    returnTo?.focus?.()
  }
  const changed = () => {
    data.reload()
    onChanged()
  }
  const setRole = (member, role) =>
    run(
      async () => {
        await setSpaceRole(space.slug, member.user, role)
        data.setData((list) =>
          list.map((each) => (each.user === member.user ? { ...each, role } : each)),
        )
      },
      `${member.name} is now ${role === 'viewer' ? 'a viewer' : 'an editor'}.`,
    )
  const remove = (member) =>
    setConfirm({
      title: `Remove ${member.name} from “${space.name}”?`,
      effect: `${member.name} can’t open its pages anymore, and the copies on their devices are deleted. Edits of theirs that hadn’t synced stay with them.`,
      confirmLabel: 'Remove',
      onConfirm: async () => {
        await removeSpaceMember(space.slug, member.user)
        say(`Removed ${member.name}.`)
        changed()
      },
    })

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex items-end bg-stone-950/30 md:items-center md:justify-center dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        event.preventDefault()
        close()
      }}
    >
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${id}-title`}
        tabIndex={-1}
        onKeyDown={(event) => {
          if (isComposing(event)) return
          if (event.key === 'Escape') {
            event.preventDefault()
            close()
          } else if (event.key === 'Tab') {
            trapTab(event, panel.current)
          }
        }}
        className="sheet-up-enter flex max-h-[85vh] w-full flex-col rounded-t-2xl border-t border-stone-200 bg-white px-4 pt-4 pb-[calc(1rem+env(safe-area-inset-bottom))] shadow-2xl shadow-stone-900/20 outline-none md:max-w-lg md:rounded-2xl md:border md:pb-4 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/50"
      >
        <div className="flex items-start gap-3">
          <div className="min-w-0 flex-1">
            <h2 id={`${id}-title`} className="text-base font-semibold break-words">
              Members of “{space.name}”
            </h2>
            <p className="mt-1 text-sm text-stone-600 dark:text-stone-300">
              Editors change its pages; viewers only read them.
            </p>
          </div>
          <button
            type="button"
            onClick={close}
            aria-label="Close members"
            className="flex size-11 shrink-0 items-center justify-center rounded-lg text-lg text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 md:size-8 dark:text-stone-400 dark:hover:bg-stone-800"
          >
            <span aria-hidden="true">×</span>
          </button>
        </div>
        <div className="mt-3 min-h-0 flex-1 space-y-3 overflow-y-auto">
          <Loaded ready={data.ready} retry={data.retry} what="its members" rows={3}>
            {(list) => (
              <ul aria-label="Members" className={rowList}>
                {list.map((member) => (
                  <MemberRow
                    key={member.user}
                    member={member}
                    self={self}
                    manages={manages}
                    busy={busy}
                    onRole={(role) => setRole(member, role)}
                    onRemove={() => remove(member)}
                  />
                ))}
              </ul>
            )}
          </Loaded>
          {manages && (
            <AddMember
              space={space}
              admin={admin}
              members={data.ready?.data ?? []}
              busy={busy}
              run={run}
              say={say}
              onAdded={changed}
            />
          )}
        </div>
        <ActionNote note={note} />
      </div>
      {/* Beside the panel, so its own keys and focus trap stay its own. */}
      {confirm && <ConfirmSheet {...confirm} onClose={() => setConfirm(null)} />}
    </div>
  )
}

// One member: name, badges and email; the owner gets a role picker and Remove… on others.
function MemberRow({ member, self, manages, busy, onRole, onRemove }) {
  const owner = member.role === 'owner'
  return (
    <li className={row}>
      <span className="min-w-0 flex-1">
        <span className="flex flex-wrap items-center gap-2">
          <span className="truncate font-medium">{member.name}</span>
          {member.user === self && <span className={badge}>You</span>}
          {member.guest && <span className={badge}>Guest</span>}
          {(owner || !manages) && <span className={accentBadge}>{ROLE_LABELS[member.role]}</span>}
        </span>
        <span className={`${muted} block break-all`}>{member.email}</span>
      </span>
      {manages && !owner && (
        <span className="flex flex-wrap items-center gap-2">
          <select
            aria-label={`Role for ${member.name}`}
            value={member.role}
            disabled={busy}
            onChange={(event) => onRole(event.target.value)}
            className={`${control} pr-6`}
          >
            {MEMBER_ROLES.map((role) => (
              <option key={role} value={role}>
                {ROLE_LABELS[role]}
              </option>
            ))}
          </select>
          <button type="button" disabled={busy} onClick={onRemove} className={control}>
            Remove…
          </button>
        </span>
      )}
    </li>
  )
}

// The owner's add field: a name or email, Peers and the server's people suggested below it as
// buttons that fill it, a role, and Add. An invite made for a new email shows until Done.
function AddMember({ space, admin, members, busy, run, say, onAdded }) {
  const { peers } = usePeers()
  const [serverPeople, setServerPeople] = useState([])
  const [text, setText] = useState('')
  // The suggestion picked, until the text changes.
  const [picked, setPicked] = useState(null)
  const [role, setRole] = useState('editor')
  const [invite, setInvite] = useState(null)
  const field = useRef(null)
  const id = useId()
  useEffect(() => {
    if (!admin) return undefined
    let current = true
    people().then(
      (list) => current && setServerPeople(list.filter((person) => !person.guest)),
      // Without them, Peers and typed emails still work.
      () => {},
    )
    return () => {
      current = false
    }
  }, [admin])

  const suggestions = picked ? [] : memberSuggestions(text, peers, serverPeople, members)
  const email = text.trim()
  const who = picked ?? (EMAIL.test(email) ? { name: null, email, user: null } : null)

  const add = async (event) => {
    event.preventDefault()
    if (!who) return
    const added = await run(async () => {
      const made = await addSpaceMember(
        space.slug,
        who.user ? { user: who.user } : { email: who.email, name: who.name ?? undefined },
        role,
      )
      const name = made.member?.name ?? who.name ?? who.email
      if (made.invite) setInvite({ ...made.invite, name, email: who.email })
      else say(`Added ${name} as ${role === 'viewer' ? 'a viewer' : 'an editor'}.`)
    })
    if (!added) return
    setText('')
    setPicked(null)
    onAdded()
  }

  if (invite) {
    return <InviteMade invite={invite} onSay={say} onDone={() => setInvite(null)} />
  }
  return (
    <form onSubmit={add} className="space-y-2">
      <div className="grid gap-2 sm:grid-cols-[1fr_auto_auto]">
        <label className="block min-w-0 text-sm text-stone-600 dark:text-stone-300">
          <span className="block">Add someone</span>
          <input
            ref={field}
            value={text}
            type="text"
            inputMode="email"
            autoComplete="off"
            spellCheck={false}
            autoCapitalize="off"
            placeholder="Name or email"
            aria-describedby={`${id}-hint`}
            onChange={(event) => {
              setText(event.target.value)
              setPicked(null)
            }}
            className={sheetField}
          />
        </label>
        <label className="block text-sm text-stone-600 dark:text-stone-300">
          <span className="block">Role</span>
          <select
            value={role}
            onChange={(event) => setRole(event.target.value)}
            className={`${sheetField} pr-8`}
          >
            {MEMBER_ROLES.map((each) => (
              <option key={each} value={each}>
                {ROLE_LABELS[each]}
              </option>
            ))}
          </select>
        </label>
        <span className="flex items-end">
          <button
            type="submit"
            aria-disabled={busy || !who || undefined}
            className="min-h-11 w-full rounded-lg bg-indigo-600 px-4 text-base font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 aria-disabled:opacity-50 aria-disabled:hover:bg-indigo-600 dark:bg-indigo-500"
          >
            Add
          </button>
        </span>
      </div>
      {suggestions.length > 0 && (
        <ul aria-label="Suggestions" className="flex flex-wrap gap-1.5">
          {suggestions.map((person) => (
            <li key={person.key}>
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  setPicked(person)
                  setText(`${person.name} <${person.email}>`)
                  field.current?.focus()
                }}
                className="inline-flex min-h-11 items-center gap-1.5 rounded-md border border-stone-200 px-2 text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:opacity-50 md:min-h-8 md:text-xs dark:border-stone-700 dark:hover:bg-stone-800"
              >
                {person.name}
                <span className="text-stone-500 dark:text-stone-400">{person.email}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <p id={`${id}-hint`} className={muted}>
        Someone with no account on the server gets a guest account and an invite.
      </p>
    </form>
  )
}

const control =
  'min-h-11 shrink-0 rounded-md border border-stone-200 bg-white px-2 text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 disabled:opacity-50 md:min-h-8 md:text-xs dark:border-stone-700 dark:bg-stone-900 dark:hover:bg-stone-800'
