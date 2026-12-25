// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ConflictNotice } from '../ConflictNotice.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  act(() =>
    root.render(
      <ConflictNotice mine="my unsaved text" reason="conflict" here onDismiss={() => {}} />,
    ),
  )
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.unstubAllGlobals()
  delete document.execCommand
})

const copyButton = () =>
  [...container.querySelectorAll('button')].find((each) => each.textContent !== 'Dismiss')

const statusSaying = (words) =>
  [...container.querySelectorAll('[role="status"]')].some((each) => each.textContent === words)

describe('ConflictNotice', () => {
  it('copies your version and says so', async () => {
    const writeText = vi.fn(() => Promise.resolve())
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
    await act(async () => copyButton().click())
    expect(writeText).toHaveBeenCalledWith('my unsaved text')
    expect(copyButton().textContent).toBe('Copied')
    expect(statusSaying('Your version copied')).toBe(true)
    expect(container.querySelector('[role="alert"]')).toBeNull()
  })

  it('falls back when the clipboard API is missing', async () => {
    vi.stubGlobal('navigator', { ...navigator, clipboard: undefined })
    let copiedText
    document.execCommand = vi.fn(() => {
      copiedText = document.querySelector('textarea[readonly]')?.value
      return true
    })
    await act(async () => copyButton().click())
    expect(document.execCommand).toHaveBeenCalledWith('copy')
    expect(copiedText).toBe('my unsaved text')
    expect(statusSaying('Your version copied')).toBe(true)
    expect(document.querySelector('textarea[readonly]')).toBeNull()
  })

  it('shows an alert when copying fails', async () => {
    const writeText = vi.fn(() => Promise.reject(new Error('denied')))
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
    document.execCommand = vi.fn(() => false)
    await act(async () => copyButton().click())
    expect(container.querySelector('[role="alert"]').textContent).toBe(
      'Couldn’t copy. Select your version above and copy it.',
    )
    expect(copyButton().textContent).toBe('Copy your version')
    expect(statusSaying('Your version copied')).toBe(false)
  })
})
