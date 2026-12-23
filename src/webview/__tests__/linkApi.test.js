import { describe, expect, it, vi } from 'vitest'
import { LinkApi, linkOf } from '../linkApi.js'

const reply = (status, body, headers = {}) =>
  new Response(body === undefined ? null : JSON.stringify(body), { status, headers })

function apiAnswering(...answers) {
  const fetcher = vi.fn(async () => answers.shift())
  return { api: new LinkApi('q4-plan-k7Hq2mXa9P', fetcher), fetcher }
}

describe('linkOf', () => {
  it.each([
    ['/s/q4-plan-k7Hq2mXa9P', 'q4-plan-k7Hq2mXa9P'],
    ['/s/k7Hq2mXa9P/', 'k7Hq2mXa9P'],
    ['/s/', null],
    ['/s/a/api/tree', null],
    ['/other/a', null],
  ])('reads %s', (pathname, link) => {
    expect(linkOf(pathname)).toBe(link)
  })
})

describe('LinkApi', () => {
  it('asks for the tree under the link, never cached', async () => {
    const tree = { owner: 'Alice', level: 'read', rootPath: 'plan.md', pages: [] }
    const { api, fetcher } = apiAnswering(reply(200, tree))
    await expect(api.tree()).resolves.toEqual(tree)
    expect(fetcher).toHaveBeenCalledWith(
      '/s/q4-plan-k7Hq2mXa9P/api/tree',
      expect.objectContaining({ method: 'GET', cache: 'no-store', credentials: 'same-origin' }),
    )
  })

  it('answers a locked link with a locked error, its body empty', async () => {
    const { api } = apiAnswering(reply(401))
    await expect(api.tree()).rejects.toMatchObject({ locked: true, notFound: false })
  })

  it('answers a link that no longer works with a not-found error', async () => {
    const { api } = apiAnswering(reply(404, { code: 'NOT_FOUND' }))
    await expect(api.page('plan.md')).rejects.toMatchObject({ notFound: true, code: 'NOT_FOUND' })
  })

  it('sends a save with its base rev, and the reader’s name when given', async () => {
    const { api, fetcher } = apiAnswering(reply(200, { text: 'B\n', rev: 'r2' }))
    await api.savePage('plan/notes.md', 'B\n', 'r1', 'Bob')
    const [url, init] = fetcher.mock.calls[0]
    expect(url).toBe('/s/q4-plan-k7Hq2mXa9P/api/page?path=plan%2Fnotes.md')
    expect(init.method).toBe('PUT')
    expect(JSON.parse(init.body)).toEqual({ text: 'B\n', rev: 'r1', displayName: 'Bob' })
  })

  it('keeps the server’s text on a conflict', async () => {
    const { api } = apiAnswering(reply(409, { code: 'CONFLICT', text: 'theirs\n', rev: 'r9' }))
    await expect(api.savePage('plan.md', 'mine\n', 'r1')).rejects.toMatchObject({
      code: 'CONFLICT',
      body: { text: 'theirs\n', rev: 'r9' },
    })
  })

  it('uploads raw bytes with the file name percent-encoded', async () => {
    const { api, fetcher } = apiAnswering(reply(200, { embed: '![[ab12cd34ef56.pdf|Plan é.pdf]]' }))
    const bytes = new Uint8Array([1, 2, 3])
    await api.upload('plan.md', bytes, 'Plan é.pdf')
    const [url, init] = fetcher.mock.calls[0]
    expect(url).toBe('/s/q4-plan-k7Hq2mXa9P/api/attachment?page=plan.md')
    expect(init.body).toBe(bytes)
    expect(init.headers['X-File-Name']).toBe('Plan%20%C3%A9.pdf')
  })

  it('sends a pasted image with no name header', async () => {
    const { api, fetcher } = apiAnswering(reply(200, { embed: 'ab12cd34ef56.png' }))
    await api.upload('plan.md', new Uint8Array([1]), null)
    expect(fetcher.mock.calls[0][1].headers).not.toHaveProperty('X-File-Name')
  })

  it('reads a file’s size with HEAD, and a hidden one as not found', async () => {
    const { api, fetcher } = apiAnswering(
      reply(200, undefined, { 'Content-Length': '2048' }),
      reply(404),
    )
    await expect(api.fileInfo('.attachments/a.png')).resolves.toEqual({ size: 2048 })
    expect(fetcher.mock.calls[0][1].method).toBe('HEAD')
    await expect(api.fileInfo('.attachments/b.png')).rejects.toMatchObject({ notFound: true })
  })

  it('posts comment operations as given', async () => {
    const { api, fetcher } = apiAnswering(reply(200, null))
    const operation = { op: 'reply', thread: 'c1', text: 'Yes', authorKey: 'a'.repeat(32) }
    await expect(api.comment('plan.md', operation)).resolves.toBeNull()
    expect(JSON.parse(fetcher.mock.calls[0][1].body)).toEqual(operation)
  })

  it('asks for own comments with the key in the body, never in the address', async () => {
    const { api, fetcher } = apiAnswering(reply(200, { ids: ['a1'] }))
    const key = 'a'.repeat(32)
    await expect(api.ownComments('plan.md', key)).resolves.toEqual({ ids: ['a1'] })
    const [url, init] = fetcher.mock.calls[0]
    expect(url).toBe('/s/q4-plan-k7Hq2mXa9P/api/comments/mine?path=plan.md')
    expect(init.method).toBe('POST')
    expect(JSON.parse(init.body)).toEqual({ authorKey: key })
  })

  it('treats a 204 as done with nothing to read', async () => {
    const { api } = apiAnswering(reply(204))
    await expect(api.unlock('correct horse')).resolves.toBeNull()
  })
})
