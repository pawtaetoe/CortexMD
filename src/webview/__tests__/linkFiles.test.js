import { describe, expect, it, vi } from 'vitest'
import { LinkError } from '../linkApi.js'
import { attachmentPath, embedOf, linkEmbeds } from '../linkFiles.js'

describe('embedOf', () => {
  it.each([
    ['![[ab12cd34ef56.pdf|Plan.pdf]]', 'Plan.pdf', { src: 'ab12cd34ef56.pdf', name: 'Plan.pdf' }],
    ['![[ab12cd34ef56.png]]\n', null, { src: 'ab12cd34ef56.png', name: null }],
    ['ab12cd34ef56.docx', 'Notes.docx', { src: 'ab12cd34ef56.docx', name: 'Notes.docx' }],
  ])('reads %j', (embed, name, expected) => {
    expect(embedOf(embed, name)).toEqual(expected)
  })
})

describe('attachmentPath', () => {
  it('puts a bare id in the attachments folder and leaves a path as it is', () => {
    expect(attachmentPath('ab12cd34ef56.png')).toBe('.attachments/ab12cd34ef56.png')
    expect(attachmentPath('.attachments/ab12cd34ef56.png')).toBe('.attachments/ab12cd34ef56.png')
  })
})

describe('linkEmbeds', () => {
  const api = (fileInfo) => ({ fileInfo, fileUrl: (path) => `/s/x/api/file?path=${path}` })

  it('describes a visible file by its address and size', async () => {
    const { describe: describeFile } = linkEmbeds(api(vi.fn(async () => ({ size: 10 }))))
    await expect(describeFile('a.png')).resolves.toEqual({
      url: '/s/x/api/file?path=.attachments/a.png',
      size: 10,
    })
  })

  it('shows a file the link can’t see as No access', async () => {
    const hidden = vi.fn(async () => Promise.reject(new LinkError(404)))
    await expect(linkEmbeds(api(hidden)).describe('a.png')).rejects.toEqual({
      problem: 'No access',
    })
  })

  it('says a file that failed to load did', async () => {
    const offline = vi.fn(async () => Promise.reject(new TypeError('offline')))
    await expect(linkEmbeds(api(offline)).describe('a.png')).rejects.toEqual({
      problem: 'Couldn’t load this file.',
    })
  })
})
