import { BlockMenu } from '../editor/components/BlockMenu.jsx'
import { AGENT_ACCESS } from './spaceRoles.js'

// A space's ⋯ menu (docs/03 §4, Shared Spaces), from its sidebar heading. Everyone gets
// Members… and Recent changes; the owner manages the space too. An archived space can only
// be deleted, by its owner.
// - `space`: as vault/spaces.js `listSpaces` gives it.
// - `anchor`, `opener`, `onClose(returnFocus)`: as for BlockMenu.
// - `onRun(id)`: 'members', 'changes', 'rename', 'agents-<access>', 'transfer', 'personal'
//   or 'delete'; the caller closes the menu.
export function SpaceMenu({ space, anchor, opener, onRun, onClose }) {
  const owner = space.role === 'owner'
  const live = !space.archived
  const see = {
    items: [
      { id: 'members', label: 'Members…' },
      { id: 'changes', label: 'Recent changes' },
    ],
  }
  const manage = {
    items: owner && live ? [{ id: 'rename', label: 'Rename' }] : [],
  }
  const agents = {
    label: 'Agent access',
    items:
      owner && live
        ? AGENT_ACCESS.map(({ id, label }) => ({
            id: `agents-${id}`,
            label,
            checked: space.agents === id,
          }))
        : [],
  }
  const hand = {
    items:
      owner && live
        ? [
            { id: 'transfer', label: 'Transfer ownership…' },
            { id: 'personal', label: 'Move back to personal…' },
          ]
        : [],
  }
  const remove = { items: owner ? [{ id: 'delete', label: 'Delete space…' }] : [] }
  const groups = [see, manage, agents, hand, remove].filter((group) => group.items.length)
  const footer = !owner && (
    <p>{space.archived ? 'This space is archived.' : 'Only its owner can change this space.'}</p>
  )
  return (
    <BlockMenu
      label={`${space.name} options`}
      groups={groups}
      anchor={anchor}
      opener={opener}
      footer={footer}
      onRun={onRun}
      onClose={onClose}
    />
  )
}
