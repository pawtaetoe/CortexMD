// The public link's own API, `/s/<link>/…` (docs/agent/phase7-plan.md, 7d Web View API).
// Same-origin requests only: the session is an HttpOnly cookie the browser sends itself.

// A failed call: `status` is the HTTP status, `code` the error contract's code, if any.
export class LinkError extends Error {
  constructor(status, body) {
    super(body?.message ?? `The server answered ${status}.`)
    // The server's own words, when it sent any.
    this.serverMessage = body?.message ?? null
    this.status = status
    this.code = body?.code ?? null
    this.body = body
  }

  // A password link without a live session.
  get locked() {
    return this.status === 401
  }

  get notFound() {
    return this.status === 404
  }
}

// The link segment of a `/s/<link>` address, as it was typed (still URL-encoded).
export function linkOf(pathname) {
  const match = /^\/s\/([^/]+)\/?$/.exec(pathname)
  return match ? match[1] : null
}

export class LinkApi {
  #base

  constructor(link, fetcher = (...args) => fetch(...args)) {
    this.link = link
    this.#base = `/s/${link}`
    this.fetch = fetcher
  }

  async #call(method, route, { query, json, body, headers = {} } = {}) {
    const url = this.#url(route, query)
    const init = { method, headers: { ...headers }, cache: 'no-store', credentials: 'same-origin' }
    if (json !== undefined) {
      init.headers['Content-Type'] = 'application/json'
      init.body = JSON.stringify(json)
    } else if (body !== undefined) {
      init.body = body
    }
    const response = await this.fetch(url, init)
    if (!response.ok) throw new LinkError(response.status, await readJson(response))
    if (response.status === 204) return null
    return readJson(response)
  }

  #url(route, query) {
    const search = query ? `?${new URLSearchParams(query)}` : ''
    return `${this.#base}/${route}${search}`
  }

  unlock(password) {
    return this.#call('POST', 'unlock', { json: { password } })
  }

  // `{ owner, level, rootPath, pages: [{ path, title, icon, parent }] }`.
  tree() {
    return this.#call('GET', 'api/tree')
  }

  // `{ path, text, rev }`.
  page(path) {
    return this.#call('GET', 'api/page', { query: { path } })
  }

  // The merged `{ text, rev }`; a merge that can't settle throws CONFLICT with the server's.
  // `displayName`, when the reader gave one, names them in the page's history.
  savePage(path, text, rev, displayName) {
    return this.#call('PUT', 'api/page', { query: { path }, json: { text, rev, displayName } })
  }

  // `{ path }` of the new page.
  createPage(parent, title) {
    return this.#call('POST', 'api/page/create', { json: { parent, title } })
  }

  binPage(path) {
    return this.#call('POST', 'api/page/bin', { json: { path } })
  }

  // `{ embed }` for the file, always under a new id. A pasted image has no name (null).
  // Header values are bytes, so the name goes percent-encoded.
  upload(page, bytes, name) {
    const headers = { 'Content-Type': 'application/octet-stream' }
    if (name) headers['X-File-Name'] = encodeURIComponent(name)
    return this.#call('POST', 'api/attachment', { query: { page }, body: bytes, headers })
  }

  fileUrl(path) {
    return this.#url('api/file', { path })
  }

  // `{ size }` of a file the link can see, read with HEAD; throws NOT_FOUND for one it can't.
  async fileInfo(path) {
    const response = await this.fetch(this.fileUrl(path), {
      method: 'HEAD',
      cache: 'no-store',
      credentials: 'same-origin',
    })
    if (!response.ok) throw new LinkError(response.status, { code: codeOf(response.status) })
    const length = response.headers.get('Content-Length')
    return { size: length === null ? null : Number(length) }
  }

  // `[{ path, title, snippet }]`.
  search(q) {
    return this.#call('GET', 'api/search', { query: { q } })
  }

  linkedFrom(path) {
    return this.#call('GET', 'api/linked-from', { query: { path } })
  }

  // The thread after `operation`, null once it is gone.
  comment(path, operation) {
    return this.#call('POST', 'api/comments', { query: { path }, json: operation })
  }

  // `{ ids }` of the page's comments `authorKey` may delete. The key goes in the body only.
  ownComments(path, authorKey) {
    return this.#call('POST', 'api/comments/mine', { query: { path }, json: { authorKey } })
  }

  eventsUrl() {
    return this.#url('api/events')
  }
}

async function readJson(response) {
  const text = await response.text().catch(() => '')
  if (!text) return null
  try {
    return JSON.parse(text)
  } catch {
    return null
  }
}

const codeOf = (status) => (status === 404 ? 'NOT_FOUND' : null)
