import { describe, expect, it } from 'vitest'
import { tabIntent } from '../openIntent.js'
import { tabShortcut } from '../tabKeys.js'

const key = (init) => ({ key: '', code: '', ...init })

describe('tabShortcut', () => {
  it.each([
    ['Ctrl+T', { key: 't', ctrlKey: true }, { kind: 'new' }],
    ['Ctrl+Shift+T', { key: 'T', ctrlKey: true, shiftKey: true }, { kind: 'reopen' }],
    ['Ctrl+W', { key: 'w', ctrlKey: true }, { kind: 'close' }],
    ['Ctrl+Tab', { key: 'Tab', ctrlKey: true }, { kind: 'step', step: 1 }],
    ['Ctrl+Shift+Tab', { key: 'Tab', ctrlKey: true, shiftKey: true }, { kind: 'step', step: -1 }],
    // WebKitGTK reports Shift+Tab (ISO_Left_Tab) with no usable key name.
    [
      'Ctrl+Shift+Tab on WebKitGTK',
      { key: 'Unidentified', code: 'Tab', ctrlKey: true, shiftKey: true },
      { kind: 'step', step: -1 },
    ],
    ['Ctrl+1', { key: '1', code: 'Digit1', ctrlKey: true }, { kind: 'number', number: 1 }],
    ['Ctrl+8', { key: '8', code: 'Digit8', ctrlKey: true }, { kind: 'number', number: 8 }],
    ['Ctrl+9', { key: '9', code: 'Digit9', ctrlKey: true }, { kind: 'number', number: 9 }],
    // The physical key on a layout whose digit row types symbols (AZERTY).
    [
      'Ctrl+& on AZERTY',
      { key: '&', code: 'Digit1', ctrlKey: true },
      { kind: 'number', number: 1 },
    ],
    ['Ctrl+T on a Cyrillic layout', { key: 'е', code: 'KeyT', ctrlKey: true }, { kind: 'new' }],
  ])('reads %s', (_, init, expected) => {
    expect(tabShortcut(key(init), false)).toEqual(expected)
  })

  it('uses ⌘ on Apple platforms, and Ctrl+Tab there too', () => {
    expect(tabShortcut(key({ key: 't', metaKey: true }), true)).toEqual({ kind: 'new' })
    expect(tabShortcut(key({ key: 't', ctrlKey: true }), true)).toBeNull()
    expect(tabShortcut(key({ key: 'Tab', ctrlKey: true }), true)).toEqual({ kind: 'step', step: 1 })
  })

  it.each([
    ['Ctrl+K, the palette', { key: 'k', ctrlKey: true }],
    ['Ctrl+Alt+1, a heading', { key: '1', code: 'Digit1', ctrlKey: true, altKey: true }],
    ['Ctrl+Shift+8, a bullet list', { key: '*', code: 'Digit8', ctrlKey: true, shiftKey: true }],
    ['Ctrl+0', { key: '0', code: 'Digit0', ctrlKey: true }],
    ['T alone', { key: 't' }],
    ['Tab alone', { key: 'Tab' }],
    ['Ctrl+W held down', { key: 'w', ctrlKey: true, repeat: true }],
  ])('leaves %s alone', (_, init) => {
    expect(tabShortcut(key(init), false)).toBeNull()
  })
})

describe('tabIntent', () => {
  it.each([
    ['a plain click', { button: 0 }, undefined],
    ['Ctrl+click', { button: 0, ctrlKey: true }, 'background'],
    ['a middle-click', { button: 1 }, 'background'],
    ['Ctrl+Shift+click', { button: 0, ctrlKey: true, shiftKey: true }, 'foreground'],
    ['Shift+middle-click', { button: 1, shiftKey: true }, 'foreground'],
    ['Shift+click', { button: 0, shiftKey: true }, undefined],
  ])('opens %s where it asks', (_, event, expected) => {
    expect(tabIntent(event, false)).toBe(expected)
  })

  it('reads ⌘ on Apple platforms, where Ctrl+click is a right-click', () => {
    expect(tabIntent({ button: 0, metaKey: true }, true)).toBe('background')
    expect(tabIntent({ button: 0, ctrlKey: true }, true)).toBeUndefined()
  })
})
