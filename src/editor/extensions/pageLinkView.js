import { Extension } from '@tiptap/core'
import { NodeSelection, Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { isPlainClick, tabIntent } from '../../tabs/openIntent.js'
import { isNoAccessLink, isPageLinkLine, isSpaceLink, linkedPath, linkTitle } from '../pageLinks.js'

export const PAGE_LINKS_KEY = new PluginKey('pageLinks')

const NO_ISSUES = { target: () => null, mount: () => () => {} }

// Wikilinks show the linked note's title and open it on click or Enter; a line holding
// only a link reads as a page block (docs/03 §3). The Markdown stays `[[target]]`.
// - `titles`, `icons`: note path to title and to page icon; replace both with `setPageTitles`.
// - `onOpen(path, title, tab)`: opens the note at `path`, in a new tab as `tab` says
//   (openIntent.js).
// - `from`: the path of the page holding the links; they resolve on its side first.
// - `onIssue(issue)`: opens the issue an `[[gh:owner/repo#12]]` chip names.
// - `issues`: `{ target(target), mount(dom, issue) }` for issue chips (issueChip.js); left
//   out, as in the public-link web view, `gh:` links are plain links.
// - `hrefFor(path)`: an address for a link to a page that exists. A read-only editor then
//   leaves Enter, Ctrl/⌘, Shift and middle clicks to the browser, which follows it.
// A projected link to what the reader can't see, `[[?<token>]]`, shows an inert No access
// (docs/06 §10, Decided Defaults 22).
export const PageLinks = Extension.create({
  name: 'pageLinks',

  addOptions() {
    return {
      titles: new Map(),
      icons: new Map(),
      onOpen: () => {},
      onIssue: () => {},
      from: '',
      issues: NO_ISSUES,
      hrefFor: null,
    }
  },

  addProseMirrorPlugins() {
    const { onOpen, onIssue, from, issues, hrefFor } = this.options
    const decorate = (pages, doc) => withDecorations(pages, doc, from, issues.target, hrefFor)
    // A link to a page that does not exist yet has nothing to open.
    const open = (state, node, tab) => {
      const issue = issues.target(node.attrs.target)
      if (issue) return onIssue(issue)
      if (isNoAccessLink(node.attrs.target)) return undefined
      const { titles } = PAGE_LINKS_KEY.getState(state)
      const path = linkedPath(node.attrs.target, titles, from)
      if (titles.has(path)) onOpen(path, titles.get(path), tab)
    }
    // The link DOM an event landed on, if any.
    const linkDom = (view, event) => {
      const dom = event.target?.closest?.('.wikilink')
      return dom && view.dom.contains(dom) ? dom : null
    }
    // The browser follows an addressed link itself, except in an editable view.
    const browserOpens = (view, dom) => !view.editable && dom.hasAttribute('href')
    // The link a middle press landed on, if any, unless the browser opens it.
    const linkAt = (view, event) => {
      const dom = event.button === 1 && linkDom(view, event)
      if (!dom || browserOpens(view, dom)) return null
      const node = view.state.doc.nodeAt(view.posAtDOM(dom, 0))
      return node?.type.name === 'wikilink' ? node : null
    }
    return [
      new Plugin({
        key: PAGE_LINKS_KEY,
        state: {
          init: (_, state) => decorate(this.options, state.doc),
          apply(tr, value) {
            const pages = tr.getMeta(PAGE_LINKS_KEY) ?? value
            if (!tr.docChanged && pages === value) return value
            return decorate(pages, tr.doc)
          },
        },
        props: {
          decorations: (state) => PAGE_LINKS_KEY.getState(state).decorations,
          nodeViews: {
            wikilink: (node, view, _getPos, decorations) =>
              linkView(node, view, decorations, issues),
          },
          handleClickOn(view, _pos, node, _nodePos, event) {
            if (node.type.name !== 'wikilink') return false
            const dom = linkDom(view, event)
            if (dom && browserOpens(view, dom) && !isPlainClick(event)) return false
            open(view.state, node, tabIntent(event))
            return true
          },
          // A middle-click opens the link in a new tab, and never pastes there.
          handleDOMEvents: {
            mousedown(view, event) {
              if (!linkAt(view, event)) return false
              event.preventDefault()
              return true
            },
            auxclick(view, event) {
              const node = linkAt(view, event)
              if (!node) return false
              event.preventDefault()
              open(view.state, node, tabIntent(event))
              return true
            },
            // An editable page opens its links itself, its address is only for copying.
            click(view, event) {
              if (view.editable && linkDom(view, event)?.hasAttribute('href')) {
                event.preventDefault()
              }
              return false
            },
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

// Replaces the titles and icons links show, e.g. after the note list reloads.
export function setPageTitles(editor, titles, icons = new Map()) {
  const current = PAGE_LINKS_KEY.getState(editor.state)
  if (current.titles === titles && current.icons === icons) return
  editor.view.dispatch(editor.state.tr.setMeta(PAGE_LINKS_KEY, { titles, icons }))
}

// Each link's title and icon, and a class on page link lines.
function withDecorations({ titles, icons }, doc, from, issueTarget, hrefFor) {
  const decorations = []
  doc.descendants((node, pos) => {
    if (isPageLinkLine(node)) {
      decorations.push(Decoration.node(pos, pos + node.nodeSize, { class: 'page-link-line' }))
    }
    if (node.type.name !== 'wikilink') return true
    if (issueTarget(node.attrs.target) || isNoAccessLink(node.attrs.target)) return false
    const path = linkedPath(node.attrs.target, titles, from)
    const title = linkTitle(node.attrs.target, titles, from)
    const missing = titles.size > 0 && !titles.has(path)
    const icon = icons.get(path) ?? null
    const href = hrefFor && titles.has(path) ? hrefFor(path) : null
    decorations.push(Decoration.node(pos, pos + node.nodeSize, {}, { title, missing, icon, href }))
    return false
  })
  return { titles, icons, decorations: DecorationSet.create(doc, decorations) }
}

function linkView(node, view, decorations, issues) {
  const dom = document.createElement('a')
  dom.className = 'wikilink'
  // Its address is for copying; dragging it would drop the address into the text.
  if (view.editable) dom.draggable = false
  // No title, path or alias: the same for a hidden page as for none.
  if (isNoAccessLink(node.attrs.target)) {
    dom.classList.add('is-no-access')
    dom.textContent = 'No access'
    dom.title = 'You don’t have access to this page'
    return { dom, update: (next) => next.type === node.type && isNoAccessLink(next.attrs.target) }
  }
  const issue = issues.target(node.attrs.target)
  if (issue) {
    dom.setAttribute('data-wikilink', node.attrs.target)
    const stop = issues.mount(dom, issue)
    return {
      dom,
      // Another target is another view.
      update: (next) => next.type === node.type && next.attrs.target === node.attrs.target,
      destroy: stop,
    }
  }
  const render = (current, decos) => {
    dom.setAttribute('data-wikilink', current.attrs.target)
    const spec = decos.find((deco) => 'title' in deco.spec)?.spec ?? {}
    const title = current.attrs.alias ?? spec.title ?? current.attrs.target
    dom.textContent = title
    // CSS shows the icon before the title, in place of the page glyph on page link lines.
    if (spec.icon) dom.setAttribute('data-icon', spec.icon)
    else dom.removeAttribute('data-icon')
    if (spec.href) dom.setAttribute('href', spec.href)
    else dom.removeAttribute('href')
    dom.classList.toggle('is-missing', Boolean(spec.missing))
    dom.title = !spec.missing
      ? `Open ${title}`
      : isSpaceLink(current.attrs.target)
        ? 'A page in a space you don’t have open'
        : 'No page with this name yet'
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
