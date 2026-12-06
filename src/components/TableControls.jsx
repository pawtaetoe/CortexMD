import { useCallback, useEffect, useRef, useState } from 'react'
import { appendLines, removeEmptyEnd, tableCellAt } from '../editor/tableCommands.js'
import { cellLines, lineItems, runLineItem } from '../editor/tableMenu.js'
import { BlockMenu } from './BlockMenu.jsx'

// How far past a table's bottom and right edges its `+` bars still count as hovered.
const REACH_PX = 28
// Pointer travel that turns a press on a `+` bar into a drag.
const DRAG_PX = 4
const GRIP_PX = 24

// Notion-style controls on the hovered table (docs/03 §3): a grip on the hovered row and
// column that opens its menu, and `+` bars below and beside the table, which add a row or
// column on click and add or take back several on drag. From the keyboard, the block
// menu (Ctrl/⌘+/) offers the caret's row and column instead.
export function TableControls({ editor, children }) {
  const wrapper = useRef(null)
  const [hover, setHover] = useState(null)
  const [menu, setMenu] = useState(null)
  const [dragging, setDragging] = useState(false)
  const pointer = useRef({ frame: 0, x: 0, y: 0 })
  const endDrag = useRef(null)

  // Where `cell`'s table, row and column sit, relative to the wrapper; null if gone.
  const place = useCallback(
    (cell) => {
      const table = editor.view.nodeDOM(cell.tablePos)?.querySelector?.('table')
      if (!table || !wrapper.current) return null
      const rows = table.rows
      const row = rows[Math.min(cell.row, rows.length - 1)]
      const column = row?.cells[Math.min(cell.column, row.cells.length - 1)]
      if (!column) return null
      const origin = wrapper.current.getBoundingClientRect()
      const frame = table.parentElement.getBoundingClientRect()
      const box = table.getBoundingClientRect()
      const rowBox = row.getBoundingClientRect()
      const columnBox = column.getBoundingClientRect()
      // The visible part, when a wide table scrolls sideways.
      const left = frame.left - origin.left
      const width = Math.min(box.right, frame.right) - frame.left
      const visibleLeft = Math.max(columnBox.left, frame.left)
      const visibleRight = Math.min(columnBox.right, frame.right)
      return {
        tablePos: cell.tablePos,
        row: row.rowIndex,
        column: column.cellIndex,
        frame: { left, top: box.top - origin.top, width, height: box.height },
        rowMiddle: rowBox.top + rowBox.height / 2 - origin.top,
        columnMiddle: (visibleLeft + visibleRight) / 2 - origin.left,
        lastRowHeight: rows[rows.length - 1].getBoundingClientRect().height,
        lastColumnWidth: rows[0].cells[rows[0].cells.length - 1].getBoundingClientRect().width,
      }
    },
    [editor],
  )

  // The table under the pointer, or the last one while the pointer is just past it,
  // over its `+` bars.
  const measure = useCallback(
    (current) => {
      if (!editor || editor.isDestroyed) return null
      const { x, y } = pointer.current
      const cell = tableCellAt(editor.view, { left: x, top: y })
      if (cell) return place(cell)
      if (!current) return null
      const table = editor.view.nodeDOM(current.tablePos)
      const rect = table?.getBoundingClientRect?.()
      const near =
        rect &&
        x >= rect.left - REACH_PX &&
        x <= rect.right + REACH_PX &&
        y >= rect.top - REACH_PX &&
        y <= rect.bottom + REACH_PX
      return near ? place(current) : null
    },
    [editor, place],
  )

  const onMouseMove = (event) => {
    // Over a grip or bar, the controls stay as they are.
    if (menu || dragging || event.target.closest?.('[data-table-control]')) return
    pointer.current.x = event.clientX
    pointer.current.y = event.clientY
    if (pointer.current.frame) return
    pointer.current.frame = requestAnimationFrame(() => {
      pointer.current.frame = 0
      setHover((current) => measure(current))
    })
  }
  useEffect(
    () => () => {
      cancelAnimationFrame(pointer.current.frame)
      endDrag.current?.()
    },
    [],
  )

  // An edit moves things: the same table and line, wherever they went now.
  useEffect(() => {
    if (!editor) return undefined
    const again = ({ transaction }) =>
      setHover((current) => {
        if (!current) return current
        const tablePos = transaction.mapping.map(current.tablePos)
        if (editor.state.doc.nodeAt(tablePos)?.type.spec.tableRole !== 'table') return null
        return place({ ...current, tablePos })
      })
    editor.on('update', again)
    return () => editor.off('update', again)
  }, [editor, place])

  // A table scrolling sideways moves its columns out from under the grips.
  const onScroll = () => !menu && !dragging && setHover(null)

  // A second click on the grip closes its menu.
  const openMenu = (kind, button) => {
    if (menu?.opener === button) return closeMenu(true)
    const rect = button.getBoundingClientRect()
    setMenu({
      kind,
      lines: cellLines(hover),
      opener: button,
      anchor: { left: rect.left, top: rect.top, bottom: rect.bottom },
    })
  }

  const closeMenu = useCallback(
    (returnFocus) => {
      setMenu(null)
      if (returnFocus) editor.commands.focus()
    },
    [editor],
  )

  const runItem = (id) => {
    const { lines } = menu
    setMenu(null)
    runLineItem(editor, lines, id)
    editor.commands.focus()
  }

  // Click adds one; dragging adds one per row or column passed, and dragging back takes
  // away only the ones this drag added, while they are still empty.
  const onBarDown = (kind, event) => {
    if (event.button !== 0) return
    event.preventDefault()
    const start = kind === 'row' ? event.clientY : event.clientX
    const step = Math.max(GRIP_PX, kind === 'row' ? hover.lastRowHeight : hover.lastColumnWidth)
    const target = { tablePos: hover.tablePos, kind }
    let added = 0
    let moved = false
    setDragging(true)
    const move = (next) => {
      const travel = (kind === 'row' ? next.clientY : next.clientX) - start
      if (Math.abs(travel) >= DRAG_PX) moved = true
      const wanted = Math.max(0, Math.round(travel / step))
      if (wanted > added && appendLines(editor, target, wanted - added)) added = wanted
      else if (wanted < added) added -= removeEmptyEnd(editor, target, added - wanted)
    }
    const stop = () => {
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', up)
      endDrag.current = null
    }
    const up = () => {
      stop()
      setDragging(false)
      if (!moved) appendLines(editor, target, 1)
    }
    // On the window, so the drag lives on whatever happens to the bar under it.
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', up)
    endDrag.current = stop
  }
  // A cancelled drag (another window took the pointer) ends here too.
  useEffect(() => {
    if (!dragging) return undefined
    const cancel = () => {
      endDrag.current?.()
      setDragging(false)
    }
    window.addEventListener('pointercancel', cancel)
    window.addEventListener('blur', cancel)
    return () => {
      window.removeEventListener('pointercancel', cancel)
      window.removeEventListener('blur', cancel)
    }
  }, [dragging])

  return (
    <div
      ref={wrapper}
      onMouseMove={onMouseMove}
      onMouseLeave={() => !menu && !dragging && setHover(null)}
      onScrollCapture={onScroll}
      className="relative"
    >
      {children}
      {hover && (
        <>
          <Grip
            label="Column options"
            open={menu?.kind === 'column'}
            style={{ left: hover.columnMiddle - GRIP_PX / 2, top: hover.frame.top - 9 }}
            wide
            onOpen={(button) => openMenu('column', button)}
          />
          <Grip
            label="Row options"
            open={menu?.kind === 'row'}
            style={{ left: hover.frame.left - 9, top: hover.rowMiddle - GRIP_PX / 2 }}
            onOpen={(button) => openMenu('row', button)}
          />
          <AddBar
            label="Add a row. Drag to add several."
            style={{
              left: hover.frame.left,
              top: hover.frame.top + hover.frame.height + 4,
              width: hover.frame.width,
              height: 18,
            }}
            onPointerDown={(event) => onBarDown('row', event)}
          />
          <AddBar
            label="Add a column. Drag to add several."
            style={{
              left: hover.frame.left + hover.frame.width + 4,
              top: hover.frame.top,
              width: 18,
              height: hover.frame.height,
            }}
            onPointerDown={(event) => onBarDown('column', event)}
          />
        </>
      )}
      {menu && (
        <BlockMenu
          groups={[{ items: lineItems(editor.state.doc, menu.lines[menu.kind]) }]}
          anchor={menu.anchor}
          label={menu.kind === 'row' ? 'Row options' : 'Column options'}
          opener={menu.opener}
          onRun={runItem}
          onClose={closeMenu}
          searchable
        />
      )}
    </div>
  )
}

function Grip({ label, open, style, wide = false, onOpen }) {
  return (
    <button
      type="button"
      data-table-control
      tabIndex={-1}
      aria-label={label}
      aria-haspopup="menu"
      aria-expanded={Boolean(open)}
      title={label}
      onMouseDown={(event) => event.preventDefault()}
      onClick={(event) => onOpen(event.currentTarget)}
      style={style}
      className={`fade-enter absolute z-10 flex items-center justify-center rounded-md border border-stone-200 bg-white text-stone-400 shadow-sm transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-600 dark:border-stone-700 dark:bg-stone-900 dark:text-stone-500 dark:hover:bg-stone-800 dark:hover:text-stone-300 ${
        wide ? 'h-[18px] w-6' : 'h-6 w-[18px]'
      } ${open ? 'bg-stone-100 text-stone-600 dark:bg-stone-800 dark:text-stone-300' : ''}`}
    >
      <span
        aria-hidden="true"
        className={`text-xs leading-none tracking-[-0.15em] ${wide ? '' : 'rotate-90'}`}
      >
        ⋯
      </span>
    </button>
  )
}

function AddBar({ label, style, onPointerDown }) {
  return (
    <button
      type="button"
      data-table-control
      tabIndex={-1}
      aria-label={label}
      title={label}
      onMouseDown={(event) => event.preventDefault()}
      onPointerDown={onPointerDown}
      style={style}
      className="fade-enter absolute z-10 flex touch-none items-center justify-center rounded-md bg-stone-100 text-sm text-stone-400 opacity-60 transition-[opacity,background-color] duration-[120ms] hover:bg-stone-200 hover:text-stone-600 hover:opacity-100 dark:bg-stone-800 dark:text-stone-500 dark:hover:bg-stone-700 dark:hover:text-stone-300"
    >
      <span aria-hidden="true">+</span>
    </button>
  )
}
