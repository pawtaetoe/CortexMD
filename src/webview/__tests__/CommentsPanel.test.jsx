// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CommentsPanel } from '../CommentsPanel.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const THREADS = [
  {
    id: 't1',
    title: 'Goals',
    comments: [
      { writer: 'Guest via link', text: 'First' },
      { writer: 'Guest via link', text: 'Second' },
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

const render = (onSend) =>
  act(() =>
    root.render(
      <CommentsPanel
        threads={THREADS}
        drafts={new Map()}
        canComment
        canResolve
        onSend={onSend}
        onCancelDraft={() => {}}
        onClose={() => {}}
      />,
    ),
  )

const button = (name) =>
  [...container.querySelectorAll('button')].find(
    (each) => each.getAttribute('aria-label') === name || each.textContent === name,
  )
const click = (element) => act(() => element.click())

describe('CommentsPanel', () => {
  it('a double click on Delete sends one delete', async () => {
    const { onSend, settle } = deferredSend()
    render(onSend)
    const first = container.querySelectorAll('[aria-label="Delete comment by Guest via link"]')[0]
    click(first)
    click(first)
    expect(onSend).toHaveBeenCalledTimes(1)
    expect(onSend).toHaveBeenCalledWith({ op: 'delete', thread: 't1', comment: 0 })
    expect(first.disabled).toBe(true)
    expect(first.getAttribute('aria-busy')).toBe('true')
    expect(first.textContent).toBe('Deleting…')
    expect(button('Resolve').disabled).toBe(true)

    await act(async () => settle().resolve())
    expect(first.disabled).toBe(false)
    expect(first.textContent).toBe('Delete')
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
