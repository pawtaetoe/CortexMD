// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CommentsPanel } from '../CommentsPanel.jsx'
import { LinkError } from '../linkApi.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const THREADS = [
  {
    id: 't1',
    title: 'Goals',
    comments: [
      { id: 'a1', writer: 'Guest via link', text: 'First' },
      { id: 'b2', writer: 'Guest via link', text: 'Second' },
    ],
  },
]

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

// An onSend that stays pending until the test settles it.
const deferredSend = () => {
  let settle
  const onSend = vi.fn(
    () =>
      new Promise((resolve, reject) => {
        settle = { resolve, reject }
      }),
  )
  return { onSend, settle: () => settle }
}

const render = (onSend, { threads = THREADS, own = ['a1', 'b2'], onClose = () => {} } = {}) =>
  act(() =>
    root.render(
      <CommentsPanel
        threads={threads}
        ownComments={new Set(own)}
        drafts={new Map()}
        canComment
        canResolve
        onSend={onSend}
        onCancelDraft={() => {}}
        onClose={onClose}
      />,
    ),
  )

const button = (name) =>
  [...container.querySelectorAll('button')].find(
    (each) => each.getAttribute('aria-label') === name || each.textContent === name,
  )
const deletes = () => [...container.querySelectorAll('[aria-label^="Delete your comment"]')]
const dialog = () => container.querySelector('[role="alertdialog"]')
const inDialog = (name) =>
  [...dialog().querySelectorAll('button')].find((each) => each.textContent === name)
const escape = () =>
  new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
const press = () => act(() => document.activeElement.dispatchEvent(escape()))
const click = (element) => act(() => element.click())

describe('CommentsPanel', () => {
  it('offers Delete only on the comments the server says are this browser’s', () => {
    // Same name and words as the other guest's.
    render(vi.fn(), { own: ['b2'] })
    expect(deletes().map((each) => each.closest('li').textContent)).toEqual([
      expect.stringContaining('Second'),
    ])
    render(vi.fn(), { own: [] })
    expect(deletes()).toEqual([])
  })

  it('asks first, with the focus on Cancel, and sends nothing when cancelled', () => {
    const onSend = vi.fn()
    const onClose = vi.fn()
    render(onSend, { onClose })
    deletes()[0].focus()
    click(deletes()[0])
    expect(dialog().textContent).toContain('“First” is removed for everyone')
    expect(document.activeElement.textContent).toBe('Cancel')
    press()
    expect(dialog()).toBeNull()
    expect(document.activeElement).toBe(deletes()[0])
    expect(onClose).not.toHaveBeenCalled()
    expect(onSend).not.toHaveBeenCalled()
  })

  it('says the thread goes too when it is the only comment', () => {
    render(vi.fn(), { threads: [{ ...THREADS[0], comments: [THREADS[0].comments[0]] }] })
    click(deletes()[0])
    expect(dialog().textContent).toContain('the thread goes too')
  })

  it('sends one delete by id, waits with both buttons off, and stays open on Esc', async () => {
    const { onSend, settle } = deferredSend()
    const onClose = vi.fn()
    render(onSend, { onClose })
    click(deletes()[1])
    const confirm = inDialog('Delete')
    click(confirm)
    click(confirm)
    expect(onSend).toHaveBeenCalledTimes(1)
    expect(onSend).toHaveBeenCalledWith({ op: 'delete', thread: 't1', commentId: 'b2' })
    expect(confirm.textContent).toBe('Working…')
    expect(confirm.disabled).toBe(true)
    expect(inDialog('Cancel').disabled).toBe(true)
    act(() => document.body.dispatchEvent(escape()))
    expect(dialog()).not.toBeNull()
    expect(onClose).not.toHaveBeenCalled()

    // The server took it: the focus goes to its thread, and the change is announced.
    render(onSend, { threads: [{ ...THREADS[0], comments: [THREADS[0].comments[0]] }] })
    await act(async () => settle().resolve())
    expect(dialog()).toBeNull()
    expect(document.activeElement).toBe(container.querySelector('[data-thread="t1"]'))
    expect(container.querySelector('[role="status"]').textContent).toBe('Comment deleted.')
  })

  it('moves the focus to the heading when the thread went with its last comment', async () => {
    const { onSend, settle } = deferredSend()
    render(onSend)
    click(deletes()[0])
    await act(async () => inDialog('Delete').click())
    render(onSend, { threads: [] })
    await act(async () => settle().resolve())
    expect(document.activeElement).toBe(container.querySelector('h2'))
  })

  it('keeps asking when a delete fails, says why, and can try again', async () => {
    const onSend = vi.fn().mockRejectedValueOnce(new TypeError('Failed to fetch'))
    render(onSend)
    click(deletes()[0])
    await act(async () => inDialog('Delete').click())
    expect(dialog().querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t reach the server',
    )
    expect(document.activeElement).toBe(inDialog('Delete'))
    expect(deletes()).toHaveLength(2)
    await act(async () => inDialog('Delete').click())
    expect(onSend).toHaveBeenCalledTimes(2)
    expect(dialog()).toBeNull()
  })

  it.each([
    [403, { code: 'POLICY_DENIED', message: 'You can only delete your own comments.' }, 'your own'],
    // A server too old to delete by id.
    [400, { code: 'PATH_INVALID', message: 'comment is missing' }, 'Refresh the page'],
  ])('shows why the server refused with %i', async (status, answer, words) => {
    render(vi.fn().mockRejectedValue(new LinkError(status, answer)))
    click(deletes()[0])
    await act(async () => inDialog('Delete').click())
    expect(dialog().querySelector('[role="alert"]').textContent).toContain(words)
  })

  it('a double click on Resolve sends one resolve', async () => {
    const { onSend, settle } = deferredSend()
    render(onSend)
    const resolve = button('Resolve')
    click(resolve)
    click(resolve)
    expect(onSend).toHaveBeenCalledTimes(1)
    expect(onSend).toHaveBeenCalledWith({ op: 'resolve', thread: 't1' })
    expect(resolve.disabled).toBe(true)
    expect(resolve.textContent).toBe('Resolving…')

    await act(async () => settle().reject(new Error('offline')))
    expect(resolve.disabled).toBe(false)
    expect(container.querySelector('[role="alert"]')).not.toBeNull()
  })
})
