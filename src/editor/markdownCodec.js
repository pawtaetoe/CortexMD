import { resolveExtensions } from '@tiptap/core'
import { MarkdownManager } from '@tiptap/markdown'
import { escapeInlineText } from './escapeMarkdownText.js'
import { createExtensions } from './extensions/index.js'

// Replaces upstream's escape-everything pass with context-aware escaping.
// Overrides a non-public method: @tiptap/markdown is pinned and the fixture tests guard upgrades.
class CanonicalMarkdownManager extends MarkdownManager {
  escapeMarkdownSyntax(text) {
    return escapeInlineText(text)
  }
}

// Converts note bodies (no frontmatter, no review block) to and from Tiptap JSON.
// Canonical body form ends with exactly one newline, or is empty.
export class MarkdownCodec {
  #manager = new CanonicalMarkdownManager({ extensions: resolveExtensions(createExtensions()) })

  parse(markdown) {
    return this.#manager.parse(markdown)
  }

  serialize(doc) {
    const markdown = this.#manager.serialize(doc).replace(/\n+$/, '')
    return markdown ? `${markdown}\n` : ''
  }
}
