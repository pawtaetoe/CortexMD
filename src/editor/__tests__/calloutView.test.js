// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { act } from 'react'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const codec = new MarkdownCodec()
let editor

afterEach(() => {
  editor?.destroy()
  document.body.replaceChildren()
})

function open(markdown, editable = true) {
  const element = document.body.appendChild(document.createElement('div'))
  editor = new Editor({
    element,
    editable,
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
}

const markdown = () => codec.serialize(editor.getJSON())
const callout = () => editor.view.dom.querySelector('aside[data-callout]')
const kindButton = () => callout().querySelector('.callout-kind')
const title = () => callout().querySelector('.callout-title')
const menuItems = () => [...document.querySelectorAll('[role="menu"] [data-item]')]

function type(input, value) {
  input.value = value
  input.dispatchEvent(new Event('input', { bubbles: true }))
}

describe('callout header', () => {
  it('shows the kind and title', () => {
    open('> [!WARNING] Mind the gap\n> Body\n')
    expect(callout().dataset.callout).toBe('WARNING')
    expect(kindButton().getAttribute('aria-label')).toBe('Warning callout. Change kind')
    expect(title().value).toBe('Mind the gap')
    expect(title().placeholder).toBe('Warning')
  })

  it('saves a typed title, trimmed, and undoes it', () => {
    open('> [!INFO]\n> Body\n')
    type(title(), ' Heads up ')
    expect(markdown()).toBe('> [!INFO] Heads up\n> Body\n')
    editor.commands.undo()
    expect(markdown()).toBe('> [!INFO]\n> Body\n')
    expect(title().value).toBe('')
  })

  it('changes kind from the menu on its icon', async () => {
    open('> [!INFO] Note\n> Body\n')
    await act(async () => kindButton().click())
    expect(kindButton().getAttribute('aria-expanded')).toBe('true')
    const labels = menuItems().map((item) => item.textContent)
    expect(labels).toEqual(['✓Info', 'Tip', 'Warning', 'Error'])
    await act(async () => menuItems()[3].click())
    expect(menuItems()).toHaveLength(0)
    expect(markdown()).toBe('> [!ERROR] Note\n> Body\n')
    expect(callout().dataset.callout).toBe('ERROR')
    expect(document.activeElement).toBe(kindButton())
  })

  it('closes the menu on a second click of its icon', async () => {
    open('> [!TIP]\n> Body\n')
    await act(async () => kindButton().click())
    await act(async () => {
      kindButton().dispatchEvent(new Event('pointerdown', { bubbles: true }))
      kindButton().click()
    })
    expect(menuItems()).toHaveLength(0)
    expect(kindButton().getAttribute('aria-expanded')).toBe('false')
  })

  it('keeps other kinds by name', () => {
    open('> [!NOTE] Agent wrote this\n> Body\n')
    expect(title().placeholder).toBe('Note')
    expect(markdown()).toBe('> [!NOTE] Agent wrote this\n> Body\n')
  })

  it('goes on from the title into the body with Enter', () => {
    open('> [!INFO] Title\n> Body\n')
    title().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    const { $from } = editor.state.selection
    expect($from.parent.textContent).toBe('Body')
    expect($from.parentOffset).toBe(0)
  })

  it('names only the kind on a read-only note', () => {
    open('> [!TIP] Hint\n> Body\n', false)
    expect(kindButton().getAttribute('aria-label')).toBe('Tip callout')
    expect(kindButton().hasAttribute('title')).toBe(false)
    expect(kindButton().disabled).toBe(true)
    expect(title().readOnly).toBe(true)
  })

  it('offers to change kind once the note becomes editable, and not after', () => {
    open('> [!TIP] Hint\n> Body\n', false)
    editor.setEditable(true)
    expect(kindButton().getAttribute('aria-label')).toBe('Tip callout. Change kind')
    expect(kindButton().title).toBe('Change kind')
    expect(kindButton().disabled).toBe(false)
    editor.setEditable(false)
    expect(kindButton().getAttribute('aria-label')).toBe('Tip callout')
    expect(title().readOnly).toBe(true)
  })
})
