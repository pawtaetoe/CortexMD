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
import { smallButton } from '../panels/settingsControls.js'
import { addPeer, editPeer, listPeers, removePeer } from '../server/account.js'
import { badge } from '../ui/badge.js'
import { ConfirmSheet } from '../ui/ConfirmSheet.jsx'
import { PeerForm } from './PeerForm.jsx'

// Settings → Peers (docs/06 §11): the people the user works with, to pick anywhere people are
// added. Kept on the server when one is on, else on this device until one is.
// - `version`: changes when the server was turned on, off or paired, reading them again.
export function PeersSettings({ version }) {
  const data = useAdminData(`peers:${version}`, listPeers)
  const { busy, note, run, say } = useAdminAction()
  const [sheet, setSheet] = useState(null)
  // The id of the peer being edited.
  const [editing, setEditing] = useState(null)
  const kept = data.ready?.data?.kept

  const add = ({ name, email, githubLogin }) =>
    run(async () => {
      await addPeer(name, email, githubLogin)
      data.reload()
    }, `Added ${name.trim()}.`)
  const save = (peer, change) =>
    run(async () => {
      await editPeer(peer.id, change)
      setEditing(null)
      data.reload()
    }, `Saved ${change.name.trim()}.`)
  const remove = (peer) =>
    setSheet({
      title: `Remove ${peer.name} from Peers?`,
      effect: 'They only leave your list. Nobody’s access changes, and they aren’t told.',
      confirmLabel: 'Remove',
      onConfirm: async () => {
        await removePeer(peer.id)
        say(`Removed ${peer.name}.`)
        data.reload()
      },
    })

  return (
    <SettingsSection
      id="peers-heading"
      title="Peers"
      description="People you work with, offered first wherever you add someone. Only you see them."
    >
      <Loaded ready={data.ready} retry={data.retry} what="your Peers" rows={2}>
        {({ peers }) =>
          peers.length === 0 ? (
            <Empty>No peers yet. Add the people you share with or assign work to.</Empty>
          ) : (
            <ul aria-label="Peers" className={rowList}>
              {peers.map((peer) =>
                editing === peer.id ? (
                  <li key={peer.id} className="px-3 py-2">
                    <PeerForm
                      initial={peer}
                      submitLabel="Save"
                      busy={busy}
                      onSubmit={(change) => save(peer, change)}
                      onCancel={() => setEditing(null)}
                    />
                  </li>
                ) : (
                  <li key={peer.id} className={row}>
                    <span className="min-w-0 flex-1">
                      <span className="flex flex-wrap items-center gap-2">
                        <span className="truncate font-medium">{peer.name}</span>
                        {peer.user && <span className={badge}>On your server</span>}
                      </span>
                      <span className={`${muted} block break-all`}>
                        {peer.email}
                        {peer.githubLogin && ` · GitHub @${peer.githubLogin}`}
                      </span>
                    </span>
                    <span className="flex gap-2">
                      <button
                        type="button"
                        disabled={busy || kept === 'saved'}
                        onClick={() => setEditing(peer.id)}
                        className={smallButton}
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        disabled={busy || kept === 'saved'}
                        onClick={() => remove(peer)}
                        className={smallButton}
                      >
                        Remove…
                      </button>
                    </span>
                  </li>
                ),
              )}
            </ul>
          )
        }
      </Loaded>
      {kept === 'saved' && (
        <p className="text-xs text-amber-800 dark:text-amber-300">
          The server isn’t answering, so these are your Peers as last read. They can change once
          it’s back.
        </p>
      )}
      {kept === 'device' && (
        <p className={muted}>
          Kept on this device. Turn on a server and they move there, to use on every device.
        </p>
      )}
      {kept !== 'saved' && data.ready?.data && (
        <PeerForm submitLabel="Add" busy={busy} onSubmit={add} />
      )}
      <ActionNote note={note} />
      {sheet && <ConfirmSheet {...sheet} onClose={() => setSheet(null)} />}
    </SettingsSection>
  )
}
