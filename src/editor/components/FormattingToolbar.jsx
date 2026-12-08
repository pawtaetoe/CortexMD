import { BubbleMenu } from '@tiptap/react/menus'
import { useEditorState } from '@tiptap/react'
import { memo, useCallback, useState } from 'react'
import { currentBlock, liveBlock } from '../blockCommands.js'
import { FORMATS, canFormat, selectionToMath, setLink } from '../formatting.js'
import { isBlockType, turnBlockInto, turnIntoItems } from '../turnInto.js'
import { isComposing } from '../../ui/keys.js'
import { IS_APPLE } from '../../panels/palette.js'
import { BlockMenu } from './BlockMenu.jsx'

const MOD = IS_APPLE ? '⌘' : 'Ctrl+'

const BUTTON =
  'flex h-7 min-w-7 items-center justify-center rounded-md px-1.5 text-sm transition-colors duration-[120ms] focus-visible:outline-2 focus-visible:outline-indigo-400'
const IDLE =
  'text-stone-600 hover:bg-stone-100 hover:text-stone-900 dark:text-stone-300 dark:hover:bg-stone-800 dark:hover:text-stone-100'
const ACTIVE = 'bg-stone-200 text-stone-900 dark:bg-stone-700 dark:text-stone-50'
const GLYPH_STYLE = {
  bold: 'font-bold',
  italic: 'italic font-serif',
  strike: 'line-through',
  code: 'font-mono text-xs',
}

// Floating toolbar over selected text (docs/03 §3): Turn into, inline styles, link and
// inline math.
export const FormattingToolbar = memo(function FormattingToolbar({ editor }) {
  const [linkDraft, setLinkDraft] = useState(null)
  const [turnMenu, setTurnMenu] = useState(null)

  const shouldShow = useCallback(
    ({ editor: current, view, element, state }) =>
      current.isEditable &&
      canFormat(state) &&
      (view.hasFocus() || element.contains(document.activeElement)),
    [],
  )

  // Which styles the selection has, and whether its block can change type.
  const active = useEditorState({
    editor,
    selector: ({ editor: current }) => {
      if (!current) return {}
      const marks = [...FORMATS.map((format) => format.mark), 'link']
      // Only worked out while the toolbar can show, so typing pays nothing for it.
      const block = canFormat(current.state) && currentBlock(current.state)
      return {
        ...Object.fromEntries(marks.map((mark) => [mark, current.isActive(mark)])),
        turnable: Boolean(block && turnIntoItems(current, [block]).length),
      }
    },
  })

  if (!editor) return null

  const openTurnMenu = (event) => {
    const block = currentBlock(editor.state)
    if (!block) return
    const rect = event.currentTarget.getBoundingClientRect()
    setTurnMenu({ block, anchor: { left: rect.left, top: rect.top, bottom: rect.bottom } })
  }

  // The menu's block, unless the note changed under it.
  const turnBlock = turnMenu && liveBlock(editor.state.doc, turnMenu.block)
  const turnItems = turnBlock
    ? turnIntoItems(editor, [turnBlock]).map((item) => ({
        id: item.id,
        label: item.title,
        checked: isBlockType(editor.state.doc, turnBlock, item),
        item,
      }))
    : []

  return (
    <BubbleMenu
      editor={editor}
      shouldShow={shouldShow}
      options={{ placement: 'top-start', offset: 8, onHide: () => setLinkDraft(null) }}
      className="fade-enter z-40 flex items-center gap-0.5 rounded-xl border border-stone-200 bg-white p-1 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      {linkDraft === null ? (
        <div role="toolbar" aria-label="Format text" className="flex items-center gap-0.5">
          {active?.turnable && (
            <>
              <button
                type="button"
                aria-haspopup="menu"
                aria-expanded={Boolean(turnBlock)}
                onMouseDown={(event) => event.preventDefault()}
                onClick={openTurnMenu}
                className={`${BUTTON} ${turnBlock ? ACTIVE : IDLE} gap-1 px-2`}
              >
                Turn into <span aria-hidden="true">▾</span>
              </button>
              <span aria-hidden="true" className="mx-0.5 h-5 w-px bg-stone-200 dark:bg-stone-700" />
            </>
          )}
          {FORMATS.map((format) => (
            <button
              key={format.mark}
              type="button"
              aria-label={format.label}
              aria-pressed={Boolean(active?.[format.mark])}
              aria-keyshortcuts={`${IS_APPLE ? 'Meta' : 'Control'}+${format.keys}`}
              title={`${format.label} (${MOD}${format.keys.replace('Shift+', IS_APPLE ? '⇧' : 'Shift+')})`}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => format.run(editor.chain().focus()).run()}
              className={`${BUTTON} ${active?.[format.mark] ? ACTIVE : IDLE}`}
            >
              <span aria-hidden="true" className={GLYPH_STYLE[format.mark]}>
                {format.glyph}
              </span>
            </button>
          ))}
          <span aria-hidden="true" className="mx-0.5 h-5 w-px bg-stone-200 dark:bg-stone-700" />
          <button
            type="button"
            aria-pressed={Boolean(active?.link)}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => setLinkDraft(editor.getAttributes('link').href ?? '')}
            className={`${BUTTON} ${active?.link ? ACTIVE : IDLE} px-2`}
          >
            Link
          </button>
          <button
            type="button"
            aria-label="Inline equation"
            title="Inline equation"
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => selectionToMath(editor)}
            className={`${BUTTON} ${IDLE} font-serif italic`}
          >
            <span aria-hidden="true">√x</span>
          </button>
        </div>
      ) : (
        <LinkField
          initial={linkDraft}
          onDone={(href) => {
            setLinkDraft(null)
            if (href === null) editor.commands.focus()
            else if (!setLink(editor, href)) editor.commands.focus()
          }}
        />
      )}
      {turnBlock && (
        <BlockMenu
          groups={[{ label: 'Turn into', items: turnItems }]}
          anchor={turnMenu.anchor}
          onRun={(id) => {
            const chosen = turnItems.find((entry) => entry.id === id)
            const block = liveBlock(editor.state.doc, turnMenu.block)
            setTurnMenu(null)
            if (chosen && block) turnBlockInto(editor, block, chosen.item)
            editor.commands.focus()
          }}
          onClose={(returnFocus) => {
            setTurnMenu(null)
            if (returnFocus) editor.commands.focus()
          }}
        />
      )}
    </BubbleMenu>
  )
})

// Address field replacing the toolbar. `onDone(href)`: the typed address (blank removes
// the link), or null to cancel.
function LinkField({ initial, onDone }) {
  const [href, setHref] = useState(initial)
  const focusInput = useCallback((element) => {
    element?.focus()
    element?.select()
  }, [])

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    if (event.key === 'Enter') {
      event.preventDefault()
      onDone(href)
    } else if (event.key === 'Escape') {
      event.preventDefault()
      onDone(null)
    }
  }

  return (
    <div className="flex items-center gap-1 px-1">
      <label htmlFor="link-field" className="sr-only">
        Link address
      </label>
      <input
        ref={focusInput}
        id="link-field"
        type="url"
        value={href}
        placeholder="Paste or type a link"
        onChange={(event) => setHref(event.target.value)}
        onKeyDown={onKeyDown}
        className="w-64 rounded-md bg-transparent px-1.5 py-1 text-sm text-stone-900 outline-none placeholder:text-stone-400 dark:text-stone-100"
      />
      <button
        type="button"
        onClick={() => onDone(href)}
        className={`${BUTTON} ${IDLE} px-2 font-medium`}
      >
        Apply
      </button>
      {initial && (
        <button type="button" onClick={() => onDone('')} className={`${BUTTON} ${IDLE} px-2`}>
          Remove
        </button>
      )}
    </div>
  )
}
