// Builds md-codec for the web view (docs/06 §10, One Codec): the WASM module and its JS glue
// in src/webview/codec/, which Vite bundles. Needs the wasm32-unknown-unknown target and
// wasm-bindgen-cli at the version Cargo.lock pins.
// Usage: node scripts/build-codec-wasm.mjs
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const run = (command, args) => execFileSync(command, args, { cwd: root, stdio: 'inherit' })

// wasm-bindgen's glue must come from the CLI of the crate's exact version.
const lock = readFileSync(join(root, 'Cargo.lock'), 'utf8')
const pinned = /name = "wasm-bindgen"\nversion = "([^"]+)"/.exec(lock)?.[1]
let installed = ''
try {
  installed = execFileSync('wasm-bindgen', ['--version'], { encoding: 'utf8' }).trim()
} catch {
  // Reported below.
}
if (!pinned || installed !== `wasm-bindgen ${pinned}`) {
  console.error(
    `md-codec's WASM build needs wasm-bindgen-cli ${pinned}, found ${installed || 'none'}. ` +
      `Install it with: cargo install wasm-bindgen-cli --version ${pinned} --locked`,
  )
  process.exit(1)
}

run('cargo', [
  'build',
  '-p',
  'md-codec',
  '--lib',
  '--features',
  'wasm',
  '--target',
  'wasm32-unknown-unknown',
  '--profile',
  'wasm',
])
run('wasm-bindgen', [
  '--target',
  'web',
  '--out-dir',
  join('src', 'webview', 'codec'),
  '--out-name',
  'md_codec',
  // Names and toolchain notes only weigh the download.
  '--remove-name-section',
  '--remove-producers-section',
  join('target', 'wasm32-unknown-unknown', 'wasm', 'md_codec.wasm'),
])
