// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { LinkedFromList } from '../LinkedFromList.jsx'
import { PageView } from '../PageView.jsx'
import { LoadFailed } from '../StatusPages.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

// Lets promises and the effects after them finish.
async function settle() {
  for (let i = 0; i < 5; i += 1) await act(async () => {})
}

// A call that fails the first time, then stays pending until the test settles it.
function failsOnceThenWaits() {
  let answer
  const call = vi
    .fn()
    .mockRejectedValueOnce(new Error('offline'))
    .mockImplementation(() => new Promise((resolve, reject) => (answer = { resolve, reject })))
  return { call, answer: () => answer }
}

const tryAgain = () =>
  [...container.querySelectorAll('button')].find((each) =>
    each.textContent.trim().startsWith('Try'),
  )

const doubleClick = async (button) => {
  await act(async () => button.click())
  await act(async () => button.click())
}

describe('PageView', () => {
  it('Try again on a failed page shows the loading skeleton', async () => {
    const { call } = failsOnceThenWaits()
    const api = { page: call }
    await act(async () =>
      root.render(
        <PageView
          api={api}
          path="plan.md"
          onOpen={() => {}}
          reloadTree={() => {}}
          onLost={() => {}}
        />,
      ),
    )
    await settle()
    expect(container.textContent).toContain('Couldn’t open this page')

    await doubleClick(tryAgain())
    expect(container.querySelector('[aria-label="Loading page"]')).not.toBeNull()
    expect(tryAgain()).toBeUndefined()
    expect(call).toHaveBeenCalledTimes(2)
  })
})

describe('LinkedFromList', () => {
  it('Try again on a failed list shows it is retrying and reads once', async () => {
    const { call, answer } = failsOnceThenWaits()
    const api = { linkedFrom: call }
    await act(async () =>
      root.render(<LinkedFromList api={api} path="plan.md" onOpen={() => {}} />),
    )
    await settle()
    expect(tryAgain().textContent).toBe('Try again')

    await doubleClick(tryAgain())
    expect(tryAgain().disabled).toBe(true)
    expect(tryAgain().getAttribute('aria-busy')).toBe('true')
    expect(tryAgain().textContent).toBe('Trying again…')
    expect(call).toHaveBeenCalledTimes(2)

    await act(async () => answer().reject(new Error('still offline')))
    await settle()
    expect(tryAgain().disabled).toBe(false)
    expect(tryAgain().hasAttribute('aria-busy')).toBe(false)
    expect(tryAgain().textContent).toBe('Try again')
  })
})

describe('LoadFailed', () => {
  it('Try again stays busy until the retry answers, and fires once', async () => {
    let finish
    const onRetry = vi.fn(() => new Promise((resolve) => (finish = resolve)))
    await act(async () => root.render(<LoadFailed onRetry={onRetry} />))
    expect(tryAgain().textContent).toBe('Try again')

    await doubleClick(tryAgain())
    expect(tryAgain().disabled).toBe(true)
    expect(tryAgain().getAttribute('aria-busy')).toBe('true')
    expect(tryAgain().textContent).toBe('Trying again…')
    expect(onRetry).toHaveBeenCalledTimes(1)

    await act(async () => finish())
    await settle()
    expect(tryAgain().disabled).toBe(false)
    expect(tryAgain().textContent).toBe('Try again')
  })

  it('Try again works when the retry answers nothing', async () => {
    const onRetry = vi.fn()
    await act(async () => root.render(<LoadFailed onRetry={onRetry} />))
    await act(async () => tryAgain().click())
    await settle()
    expect(onRetry).toHaveBeenCalledTimes(1)
    expect(tryAgain().disabled).toBe(false)
  })
})
