// The web view's Markdown codec: md-codec's WASM build, the Rust the app and server use, so a
// page reads and saves the same everywhere (docs/06 §10, One Codec). Built into ./codec/ by
// scripts/build-codec-wasm.mjs; `loadCodec` must finish before a page opens.
import init, { initSync, parse, serialize } from './codec/md_codec.js'

// Fetches and compiles the module from /s/_assets/.
export const loadCodec = () => init()

// For tests, which read the module's bytes from disk.
export const loadCodecFrom = (bytes) => initSync({ module: bytes })

// Note bodies (no frontmatter, no review block) to and from Tiptap JSON. A body is written
// ending in exactly one newline, or empty.
export const codec = {
  parse: (markdown) => JSON.parse(parse(markdown)),
  serialize: (doc) => serialize(JSON.stringify(doc)),
}
