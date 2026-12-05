// Builds the cortex-extract helper where Tauri bundles sidecars (docs/02 §2).
// Usage: node scripts/build-sidecar.mjs [--release]
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const release = process.argv.includes('--release')
const exe = process.platform === 'win32' ? '.exe' : ''

const cargoArgs = ['build', '-p', 'vault-core', '--bin', 'cortex-extract']
execFileSync('cargo', release ? [...cargoArgs, '--release'] : cargoArgs, {
  cwd: root,
  stdio: 'inherit',
})

// Tauri looks for `<name>-<target triple>` and strips the suffix when bundling.
const triple = execFileSync('rustc', ['--print', 'host-tuple'], { encoding: 'utf8' }).trim()
const built = join(root, 'target', release ? 'release' : 'debug', `cortex-extract${exe}`)
const sidecars = join(root, 'src-tauri', 'binaries')
mkdirSync(sidecars, { recursive: true })
copyFileSync(built, join(sidecars, `cortex-extract-${triple}${exe}`))
