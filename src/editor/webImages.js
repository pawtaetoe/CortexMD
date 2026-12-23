// Web images in a note, `![alt](https://…)`: the codec keeps their source as text with the
// `plainLink` mark, and this reads where each one is. Mirrors the app's `web_images.dart`;
// both pass `__tests__/webImages.json`.

const ESCAPE = /\\([!-/:-@[-`{-~])|&(?:#x([0-9a-f]{1,6})|#(\d{1,7})|(amp|lt|gt|quot|apos));/gi
const ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" }
const ANGLED = /<((?:\\.|[^<>\\\n])*)>/y
// What may follow the address: a title, then the end.
const TITLE_AND_END = /(?:\s+(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\((?:\\.|[^()\\])*\)))?\s*\)/y
const SPACES = /\s*/y
const DEFINITION = /^ {0,3}\[((?:\\.|[^[\]\\])+)\]:[ \t]*\n?[ \t]*/gm

const matchAt = (pattern, source, at) => {
  pattern.lastIndex = at
  return pattern.exec(source)
}

// `source` as it reads: escapes and entities resolved.
const plainText = (source) =>
  source.replace(ESCAPE, (_, escaped, hex, decimal, name) => {
    if (escaped) return escaped
    if (name) return ENTITIES[name.toLowerCase()]
    const code = hex ? parseInt(hex, 16) : Number(decimal)
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '\ufffd'
  })

const labelKey = (label) => label.trim().replace(/\s+/g, ' ').toLowerCase()

// The index of the bracket closing the one at `open`, or -1.
function closingBracket(source, open) {
  let depth = 0
  for (let at = open; at < source.length; at += 1) {
    const char = source[at]
    if (char === '\\') at += 1
    else if (char === '[') depth += 1
    else if (char === ']') {
      depth -= 1
      if (depth === 0) return at
    }
  }
  return -1
}

// The link address at `at`, `{ address, end }`, or null.
function addressAt(source, at) {
  const angled = matchAt(ANGLED, source, at)
  if (angled) return { address: plainText(angled[1]), end: ANGLED.lastIndex }
  let depth = 0
  let end = at
  for (; end < source.length; end += 1) {
    const char = source[end]
    if (char <= ' ') break
    if (char === '\\') end += 1
    else if (char === '(') depth += 1
    else if (char === ')') {
      if (depth === 0) break
      depth -= 1
    }
  }
  end = Math.min(end, source.length)
  return end > at ? { address: plainText(source.slice(at, end)), end } : null
}

// The addresses `source` defines, `[label]: address`, added to `definitions`; the first wins.
function readDefinitions(source, definitions) {
  for (const match of source.matchAll(DEFINITION)) {
    const key = labelKey(match[1])
    const found = addressAt(source, match.index + match[0].length)
    if (found && !definitions.has(key)) definitions.set(key, found.address)
  }
}

// The image whose `!` is at `at`, `{ alt, address, end }`, or null.
function imageAt(source, at, definitions) {
  const close = closingBracket(source, at + 1)
  if (close < 0) return null
  const label = source.slice(at + 2, close)
  const alt = plainText(label).replace(/\s+/g, ' ').trim()
  if (source[close + 1] === '(') {
    const found = addressAt(source, close + 2 + matchAt(SPACES, source, close + 2)[0].length)
    if (found && matchAt(TITLE_AND_END, source, found.end)) {
      return { alt, address: found.address, end: TITLE_AND_END.lastIndex }
    }
  }
  const second = source[close + 1] === '[' ? closingBracket(source, close + 1) : -1
  const named = second < 0 ? '' : source.slice(close + 2, second)
  const address = definitions.get(labelKey(named || label))
  return address === undefined ? null : { alt, address, end: Math.max(second, close) + 1 }
}

// The web images of `sources`, the note's `plainLink` texts in order: for each text, its
// images as `{ alt, address }`. Images whose address can't be loaded are left out.
export function webImagesIn(sources) {
  const definitions = new Map()
  for (const source of sources) readDefinitions(source, definitions)
  return sources.map((source) => {
    const images = []
    for (let at = 0; at < source.length; at += 1) {
      if (source[at] === '\\') at += 1
      else if (source.startsWith('![', at)) {
        const image = imageAt(source, at, definitions)
        if (!image) continue
        at = image.end - 1
        if (webAddress(image.address)) images.push({ alt: image.alt, address: image.address })
      }
    }
    return images
  })
}

// `address` as a URL that may be loaded, or null: http and https only, with no user name or
// password, which would be sent.
export function webAddress(address) {
  if (!/^https?:\/\/[^/?#\\]/i.test(address) || /\p{Cc}/u.test(address)) return null
  const url = URL.canParse(address) ? new URL(address) : null
  return url && !url.username && !url.password ? url : null
}

// Whether `url` names this computer or its network. Only the name is known here, so a public
// name that resolves to a private address isn't caught.
export function isLocalAddress(url) {
  const host = url.hostname.replace(/\.$/, '')
  if (host.startsWith('[')) return !/^\[[23]/.test(host)
  const ip = /^(\d+)\.(\d+)\.\d+\.\d+$/.exec(host)
  if (!ip) return !host.includes('.') || /\.(localhost|local|internal|lan|home\.arpa)$/.test(host)
  const [first, second] = [Number(ip[1]), Number(ip[2])]
  return (
    [0, 10, 127].includes(first) ||
    first >= 224 ||
    (first === 100 && second >= 64 && second < 128) ||
    (first === 169 && second === 254) ||
    (first === 172 && second >= 16 && second < 32) ||
    (first === 192 && second === 168)
  )
}

// What a picture is called: its alt text, else the website it is on.
export const pictureLabel = ({ alt, address }) =>
  alt || `Image from ${webAddress(address).hostname}`
