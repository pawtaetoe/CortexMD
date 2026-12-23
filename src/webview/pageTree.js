// The link's pages (`api/tree`'s `pages`) as a tree under the shared page, siblings sorted
// by title as the app's sidebar sorts them (docs/01 §1).
export class PageTree {
  constructor({ rootPath, pages }) {
    this.rootPath = rootPath
    this.titles = new Map(pages.map((page) => [page.path, page.title]))
    this.icons = new Map(pages.filter((page) => page.icon).map((page) => [page.path, page.icon]))
    this.parents = new Map([[rootPath, null]])
    this.children = new Map()
    for (const page of pages) {
      if (page.path === rootPath) continue
      // A page whose parent is not listed shows under the shared page.
      const parent = this.titles.has(page.parent) ? page.parent : rootPath
      this.parents.set(page.path, parent)
      const siblings = this.children.get(parent) ?? []
      siblings.push(page)
      this.children.set(parent, siblings)
    }
    for (const siblings of this.children.values()) {
      siblings.sort((a, b) => a.title.localeCompare(b.title, undefined, { sensitivity: 'base' }))
    }
  }

  has(path) {
    return this.titles.has(path)
  }

  childrenOf(path) {
    return this.children.get(path) ?? []
  }

  // The pages holding `path`, the shared page first, without `path` itself.
  ancestors(path) {
    const trail = []
    let parent = this.parents.get(path) ?? null
    while (parent !== null && this.has(parent) && !trail.includes(parent)) {
      trail.unshift(parent)
      parent = this.parents.get(parent) ?? null
    }
    return trail
  }
}
