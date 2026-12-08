import { MembersSheet } from './MembersSheet.jsx'
import {
  DeleteSpaceSheet,
  MakeSpaceSheet,
  MoveBackSheet,
  NewSpaceSheet,
  RenameSpaceSheet,
  TransferSheet,
} from './SpaceSheets.jsx'

// The sheet a space's ⋯ menu, New space or Make into a space… opened.
// - `dialog`: `{ kind, space?, page? }`, `kind` 'new', 'members', 'rename', 'transfer',
//   'personal', 'delete' or 'make' (with `page` as MakeSpaceSheet takes it).
// - `account`: account.js `me()`, for who is "You" and whether the admin's people show.
// - `onDone(dialog, result)`: its change was made; `onChanged()`: members changed;
//   `onClose()`: gone.
export function SpaceDialogs({ dialog, account, onDone, onChanged, onClose }) {
  const { kind, space } = dialog
  // Not waited for: the sheet closes as soon as its change is made.
  const done = (result) => {
    onDone(dialog, result)
  }
  if (kind === 'new') return <NewSpaceSheet onDone={done} onClose={onClose} />
  if (kind === 'make') return <MakeSpaceSheet page={dialog.page} onDone={done} onClose={onClose} />
  if (kind === 'members') {
    return (
      <MembersSheet
        space={space}
        self={account?.user ?? null}
        admin={Boolean(account?.admin)}
        onChanged={onChanged}
        onClose={onClose}
      />
    )
  }
  const Sheet = {
    rename: RenameSpaceSheet,
    transfer: TransferSheet,
    personal: MoveBackSheet,
    delete: DeleteSpaceSheet,
  }[kind]
  return <Sheet space={space} onDone={done} onClose={onClose} />
}
