import { describe, expect, it } from 'vitest'
import codes from '../errorCodes.json'
import { ERROR_MESSAGES, errorMessage } from '../vault.js'

// errorCodes.json is checked against vault-core's ErrorCode by a src-tauri test.
describe('error messages', () => {
  it('has plain words for exactly the codes the backend sends', () => {
    expect(Object.keys(ERROR_MESSAGES).sort()).toEqual([...codes].sort())
    for (const code of codes) expect(ERROR_MESSAGES[code]).toMatch(/^[A-Z].+\.$/)
  })

  // Compared as literals in NoteEditor, HistoryPanel, ConflictCompare, embedView and noteSaver.
  it('still sends the codes the webview branches on', () => {
    expect(codes).toEqual(expect.arrayContaining(['STALE_REV', 'NOT_FOUND', 'FILE_IN_USE']))
  })

  it('shows the backend’s own message when it sends one', () => {
    const held = { code: 'FILE_IN_USE', message: '“Plan.md” is open in another app.' }
    expect(errorMessage(held)).toBe('“Plan.md” is open in another app.')
  })

  it('shows the words for the code when the backend sends none', () => {
    expect(errorMessage({ code: 'NO_VAULT' })).toBe(
      'No vault is open. Choose a vault folder, or restart CortexMD.',
    )
  })

  it('falls back for an unknown code or no error at all', () => {
    expect(errorMessage({ code: 'SOMETHING_NEW' })).toBe('Something went wrong. Try again.')
    expect(errorMessage(undefined)).toBe('Something went wrong. Try again.')
  })
})
