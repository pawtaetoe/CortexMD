// Runs the benchmark harnesses and fails if any is over budget (docs/05 §6).
import { spawnSync } from 'node:child_process'

let failed = false
for (const script of ['bench:vault', 'bench:editor', 'bench:ui']) {
  // Shell so `yarn` resolves to yarn.cmd on Windows.
  const { status } = spawnSync('yarn', ['-s', script], { stdio: 'inherit', shell: true })
  if (status !== 0) failed = true
}
process.exit(failed ? 1 : 0)
