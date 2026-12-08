import { useEffect, useState } from 'react'
import { ConfirmSheet, sheetField } from '../ui/ConfirmSheet.jsx'
import { errorMessage } from '../vault/vault.js'
import {
  createSpace,
  deleteSpace,
  makeSpace,
  onSpaceCopyProgress,
  renameSpace,
  spaceMembers,
  spaceToPersonal,
  transferSpace,
} from '../vault/spaces.js'

// The sheets a space's changes go through (docs/06 §6), each a ConfirmSheet: a bottom sheet
// on a phone, a dialog otherwise. Each calls `onDone(result)` once its change is made, then
// closes through `onClose()`.

// A space's name, typed: `value`, `onChange(text)`.
function NameField({ value, onChange }) {
  return (
    <label className="block text-sm text-stone-600 dark:text-stone-300">
      <span className="block">Space name</span>
      <input
        autoFocus
        value={value}
        maxLength={80}
        autoComplete="off"
        onChange={(event) => onChange(event.target.value)}
        className={sheetField}
      />
    </label>
  )
}

// How far a copy into or out of a space has got; a fixed slot, so nothing moves as it fills.
function CopyProgress({ progress }) {
  return (
    <p role="status" className="min-h-5 text-sm text-stone-600 dark:text-stone-300">
      {progress?.total > 0 ? `Copied ${progress.done} of ${progress.total} pages…` : ''}
    </p>
  )
}

// Runs `copy()` while following its progress in `onProgress`.
async function withProgress(onProgress, copy) {
  const stop = await onSpaceCopyProgress(onProgress).catch(() => () => {})
  try {
    return await copy()
  } finally {
    stop()
  }
}

const pages = (count) => (count === 1 ? '1 sub-page' : `${count} sub-pages`)
const members = (count) => (count === 1 ? '1 member' : `${count} members`)

// New space…, from the foot of the Spaces group.
export function NewSpaceSheet({ onDone, onClose }) {
  const [name, setName] = useState('')
  return (
    <ConfirmSheet
      title="New space"
      effect="A space holds pages you share with the people you add. You’re its owner."
      confirmLabel="Create space"
      tone="primary"
      ready={name.trim() !== ''}
      onConfirm={async () => onDone(await createSpace(name.trim()))}
      onClose={onClose}
    >
      <NameField value={name} onChange={setName} />
    </ConfirmSheet>
  )
}

// Rename, from the space's ⋯ menu; its slug, and so its links, stay as they are.
export function RenameSpaceSheet({ space, onDone, onClose }) {
  const [name, setName] = useState(space.name)
  const next = name.trim()
  return (
    <ConfirmSheet
      title={`Rename “${space.name}”`}
      effect={`Every member sees the new name. Links and agents keep reaching it as @${space.slug}.`}
      confirmLabel="Rename"
      tone="primary"
      ready={next !== '' && next !== space.name}
      onConfirm={async () => {
        await renameSpace(space.slug, next)
        onDone(next)
      }}
      onClose={onClose}
    >
      <NameField value={name} onChange={setName} />
    </ConfirmSheet>
  )
}

// Delete space…, the owner typing its name first (docs/06 §6).
export function DeleteSpaceSheet({ space, onDone, onClose }) {
  const who =
    space.members > 1
      ? `It goes for all ${members(space.members)}, you included,`
      : 'It goes for you, its only member,'
  return (
    <ConfirmSheet
      title={`Delete “${space.name}”?`}
      effect={`${who} with every page in it. The server keeps a copy for 30 days, which its admin can restore.`}
      confirmLabel="Delete space"
      typeToConfirm={space.name}
      onConfirm={async () => {
        await deleteSpace(space.slug)
        onDone()
      }}
      onClose={onClose}
    />
  )
}

// Transfer ownership…: picks another full member to own the space; the owner stays an editor.
export function TransferSheet({ space, onDone, onClose }) {
  // null while loading, `{ list }` or `{ error }`.
  const [found, setFound] = useState(null)
  const [reads, setReads] = useState(0)
  const [user, setUser] = useState(null)
  useEffect(() => {
    let current = true
    spaceMembers(space.slug).then(
      (list) => current && setFound({ list }),
      (error) => current && setFound({ error: errorMessage(error) }),
    )
    return () => {
      current = false
    }
  }, [space.slug, reads])
  // Guests can't own a space, as they can't make one (docs/06 §3).
  const candidates = found?.list?.filter((member) => member.role !== 'owner' && !member.guest)
  const picked = candidates?.find((member) => member.user === user)
  return (
    <ConfirmSheet
      title={`Transfer “${space.name}”`}
      effect="The member you choose becomes its owner, who manages its members and settings. You stay on as an editor."
      confirmLabel="Transfer"
      tone="primary"
      // The members load after it opens, so Cancel holds the focus meanwhile.
      focusCancel
      ready={Boolean(picked)}
      onConfirm={async () => {
        await transferSpace(space.slug, picked.user)
        onDone(picked)
      }}
      onClose={onClose}
    >
      {!found ? (
        <div aria-hidden="true" className="space-y-2">
          <div className="h-11 rounded-lg bg-stone-100 dark:bg-stone-800" />
          <div className="h-11 rounded-lg bg-stone-100 dark:bg-stone-800" />
        </div>
      ) : found.error ? (
        <p role="alert" className="flex items-center gap-2 text-sm">
          <span className="min-w-0 flex-1">Couldn’t read its members. {found.error}</span>
          <button
            type="button"
            onClick={() => {
              setFound(null)
              setReads((count) => count + 1)
            }}
            className={choiceButton}
          >
            Retry
          </button>
        </p>
      ) : !candidates.length ? (
        <p className="text-sm text-stone-600 dark:text-stone-300">
          There’s nobody to hand it to yet. Add a member who isn’t a guest first.
        </p>
      ) : (
        <fieldset className="space-y-1">
          <legend className="mb-1 text-sm text-stone-600 dark:text-stone-300">New owner</legend>
          {candidates.map((member) => (
            <label
              key={member.user}
              className="flex min-h-11 cursor-pointer items-center gap-3 rounded-lg px-2 transition-colors duration-[120ms] hover:bg-stone-100 dark:hover:bg-stone-800"
            >
              <input
                type="radio"
                name="new-owner"
                checked={user === member.user}
                onChange={() => setUser(member.user)}
                className="size-4 accent-indigo-600"
              />
              <span className="min-w-0">
                <span className="block truncate text-base">{member.name}</span>
                <span className="block truncate text-xs text-stone-500 dark:text-stone-400">
                  {member.email}
                </span>
              </span>
            </label>
          ))}
        </fieldset>
      )}
    </ConfirmSheet>
  )
}

// Make into a space… on a Server page: it and its sub-pages move into a new space, named as
// the page to start with (docs/06 §6). `page`: `{ path, title, subPages }`.
export function MakeSpaceSheet({ page, onDone, onClose }) {
  const [name, setName] = useState(page.title)
  const [progress, setProgress] = useState(null)
  const what = page.subPages ? `“${page.title}” and its ${pages(page.subPages)}` : `“${page.title}”`
  return (
    <ConfirmSheet
      title="Make into a space"
      effect={`${what} move out of your pages into a new space, where you’re the owner and can add members. Your pages that link to them are changed to link there.`}
      confirmLabel="Make space"
      tone="primary"
      ready={name.trim() !== ''}
      onConfirm={async () => {
        const space = await withProgress(setProgress, () => makeSpace(page.path, name.trim()))
        onDone(space)
      }}
      onClose={onClose}
    >
      <NameField value={name} onChange={setName} />
      <CopyProgress progress={progress} />
    </ConfirmSheet>
  )
}

// Move back to personal…: copies the space into the owner's Server pages, then archives it.
export function MoveBackSheet({ space, onDone, onClose }) {
  const [progress, setProgress] = useState(null)
  const others = space.members - 1
  const after =
    others > 0
      ? `its ${members(others)} besides you can still read it, but nobody can change it.`
      : 'nobody can change it.'
  return (
    <ConfirmSheet
      title={`Move “${space.name}” back to your pages?`}
      effect={`Its pages are copied under a new page “${space.name}” in your Server pages. Then the space is archived: ${after}`}
      confirmLabel="Move back"
      tone="primary"
      focusCancel
      onConfirm={async () => {
        await withProgress(setProgress, () => spaceToPersonal(space.slug))
        onDone()
      }}
      onClose={onClose}
    >
      <CopyProgress progress={progress} />
    </ConfirmSheet>
  )
}

const choiceButton =
  'shrink-0 rounded-md border border-stone-200 px-2 py-1 text-sm transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:border-stone-700 dark:hover:bg-stone-800'
