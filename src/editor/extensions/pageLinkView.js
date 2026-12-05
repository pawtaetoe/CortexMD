import { Extension } from '@tiptap/core'
import { NodeSelection, Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { isPageLinkLine, linkTitle, targetPath } from '../pageLinks.js'

export const PAGE_LINKS_KEY = new PluginKey('pageLinks')

// Wikilinks show the linked note's title and open it on click or Enter; a line holding
// only a link reads as a page block (docs/03 §3). The Markdown stays `[[target]]`.
// - `titles`: note path to title; replace it later with `setPageTitles`.
// - `onOpen(path, title)`: opens the note at `path`.
export const PageLinks = Extension.create({
  name: 'pageLinks',

  addOptions() {
    return { titles: new Map(), onOpen: () => {} }
  },

  addProseMirrorPlugins() {
    const { onOpen } = this.options
    // A link to a page that does not exist yet has nothing to open.
    const open = (state, node) => {
      const { titles } = PAGE_LINKS_KEY.getState(state)
      const path = targetPath(node.attrs.target)
      if (titles.has(path)) onOpen(path, titles.get(path))
    }
    return [
      new Plugin({
        key: PAGE_LINKS_KEY,
        state: {
          init: (_, state) => withDecorations(this.options.titles, state.doc),
          apply(tr, value) {
            const titles = tr.getMeta(PAGE_LINKS_KEY) ?? value.titles
            if (!tr.docChanged && titles === value.titles) return value
            return withDecorations(titles, tr.doc)
          },
        },
        props: {
          decorations: (state) => PAGE_LINKS_KEY.getState(state).decorations,
          nodeViews: {
            wikilink: (node, _view, _getPos, decorations) => linkView(node, decorations),
          },
          handleClickOn(view, _pos, node) {
            if (node.type.name !== 'wikilink') return false
            open(view.state, node)
            return true
          },
          handleKeyDown(view, event) {
            const { selection } = view.state
            if (event.key !== 'Enter' || !(selection instanceof NodeSelection)) return false
            if (selection.node.type.name !== 'wikilink') return false
            open(view.state, selection.node)
            return true
          },
        },
      }),
    ]
  },
})

// Replaces the titles links show, e.g. after the note list reloads.
export function setPageTitles(editor, titles) {
  if (PAGE_LINKS_KEY.getState(editor.state).titles === titles) return
  editor.view.dispatch(editor.state.tr.setMeta(PAGE_LINKS_KEY, titles))
}

// Each link's title, and a class on page link lines.
function withDecorations(titles, doc) {
  const decorations = []
  doc.descendants((node, pos) => {
    if (isPageLinkLine(node)) {
      decorations.push(Decoration.node(pos, pos + node.nodeSize, { class: 'page-link-line' }))
    }
    if (node.type.name !== 'wikilink') return true
    const title = linkTitle(node.attrs.target, titles)
    const missing = titles.size > 0 && !titles.has(targetPath(node.attrs.target))
    decorations.push(Decoration.node(pos, pos + node.nodeSize, {}, { title, missing }))
    return false
  })
  return { titles, decorations: DecorationSet.create(doc, decorations) }
}

function linkView(node, decorations) {
  const dom = document.createElement('a')
  dom.className = 'wikilink'
  const render = (current, decos) => {
    dom.setAttribute('data-wikilink', current.attrs.target)
    const spec = decos.find((deco) => 'title' in deco.spec)?.spec ?? {}
    const title = current.attrs.alias ?? spec.title ?? current.attrs.target
    dom.textContent = title
    dom.classList.toggle('is-missing', Boolean(spec.missing))
    dom.title = spec.missing ? 'No page with this name yet' : `Open ${title}`
  }
  render(node, decorations)
  return {
    dom,
    update(next, nextDecorations) {
      if (next.type !== node.type) return false
      node = next
      render(next, nextDecorations)
      return true
    },
  }
}
