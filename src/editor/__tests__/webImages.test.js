import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { isLocalAddress, pictureLabel, webAddress, webImagesIn } from '../webImages.js'

const { notes } = JSON.parse(readFileSync(join(import.meta.dirname, 'webImages.json'), 'utf8'))

describe('webImagesIn', () => {
  it.each(notes)('reads $name', ({ sources, images }) => {
    const found = webImagesIn(sources)
    expect(found.map((each) => each.map(({ alt, address }) => [alt, address]))).toEqual(images)
  })
})

describe('webAddress', () => {
  it('takes http and https only, with no user name or password', () => {
    expect(webAddress('HTTPS://a.example/x.png').href).toBe('https://a.example/x.png')
    expect(webAddress('http://a.example/x.png').href).toBe('http://a.example/x.png')
    for (const address of [
      'javascript:alert(1)',
      'data:image/svg+xml,<svg/>',
      'file:///etc/passwd',
      'blob:https://a.example/1',
      '//a.example/x.png',
      'https://me@a.example/x.png',
      'https://:pw@a.example/x.png',
      'https:\\\\a.example',
      'java\nscript:alert(1)',
      'https://a.example/\u0000',
      '',
    ]) {
      expect(webAddress(address), address).toBeNull()
    }
  })
})

describe('isLocalAddress', () => {
  const isLocal = (host) => isLocalAddress(webAddress(`https://${host}/x.png`))

  it.each([
    'localhost',
    'app.localhost',
    'router',
    'nas.local',
    'nas.local.',
    '127.0.0.1',
    // The same address, written as browsers also read it.
    '2130706433',
    '0x7f.1',
    '0.0.0.0',
    '10.1.2.3',
    '100.64.0.1',
    '100.127.255.255',
    '169.254.169.254',
    '172.16.0.1',
    '172.31.255.255',
    '192.168.1.1',
    '224.0.0.1',
    '[::1]',
    '[::ffff:192.168.1.1]',
    '[fd00::1]',
    '[fe80::1]',
  ])('%s is on the local network', (host) => expect(isLocal(host)).toBe(true))

  it.each([
    'a.example',
    'local.example',
    '8.8.8.8',
    '100.63.255.255',
    '100.128.0.0',
    '172.15.0.1',
    '172.32.0.1',
    '[2606:4700::1111]',
  ])('%s is not', (host) => expect(isLocal(host)).toBe(false))
})

it('a picture without alt text is named after its website', () => {
  expect(pictureLabel({ alt: 'Chart', address: 'https://a.example/x.png' })).toBe('Chart')
  expect(pictureLabel({ alt: '', address: 'https://a.example/x.png' })).toBe('Image from a.example')
})
