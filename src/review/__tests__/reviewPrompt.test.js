import { afterEach, describe, expect, it, vi } from 'vitest'
import { copyText } from '../../ui/clipboard.js'
import { orderCards } from '../cards.js'
import { agentPath, requestReview, reviewPrompt } from '../reviewPrompt.js'

vi.mock('../../ui/clipboard.js', () => ({ copyText: vi.fn(async () => {}) }))

afterEach(() => vi.clearAllMocks())

describe('agentPath', () => {
  it('names a page as the agent’s tools do on each side', () => {
    expect(agentPath('server:notes/a.md', true)).toBe('notes/a.md')
    expect(agentPath('notes/a.md', true)).toBe('@local/notes/a.md')
    expect(agentPath('notes/a.md', false)).toBe('notes/a.md')
  })
})

describe('reviewPrompt', () => {
  it('names the page, the tool and the mode, and asks for a fresh rev_hash', () => {
    const prompt = reviewPrompt({
      path: 'essay.md',
      title: 'Essay',
      mode: 'comment_only',
      serverActive: false,
    })
    expect(prompt).toContain('“Essay” (essay.md)')
    expect(prompt).toContain('kb_review_note tool, mode comment_only')
    expect(prompt).toContain('kb_read')
    expect(prompt).toContain('Leave out `suggestion`')
    const suggest = reviewPrompt({ path: 'essay.md', title: 'Essay', mode: 'suggest' })
    expect(suggest).toContain('as `suggestion`')
  })
})

describe('requestReview', () => {
  const saver = (mode) => ({ base: { properties: { review_mode: mode } }, setProperty: vi.fn() })

  it('sets review_mode when it differs and copies the prompt', async () => {
    const page = saver('comment_only')
    await requestReview({ saver: page, path: 'a.md', title: 'A', mode: 'suggest' })
    expect(page.setProperty).toHaveBeenCalledExactlyOnceWith('review_mode', 'suggest')
    expect(copyText).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('mode suggest'))
  })

  it('leaves the page alone when the mode is already set', async () => {
    const page = saver('suggest')
    await requestReview({ saver: page, path: 'a.md', title: 'A', mode: 'suggest' })
    expect(page.setProperty).not.toHaveBeenCalled()
    expect(copyText).toHaveBeenCalledOnce()
  })
})

describe('orderCards', () => {
  it('follows the passages, then the block for comments whose passage is gone', () => {
    const cards = ['c1', 'c2', 'c3', 'c4'].map((id) => ({ id }))
    expect(orderCards(cards, ['c3', 'c1']).map((card) => card.id)).toEqual(['c3', 'c1', 'c2', 'c4'])
  })
})
