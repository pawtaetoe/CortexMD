import { defineConfig, mergeConfig } from 'vitest/config'
import viteConfig from '../vite.config.js'

// Editor benchmark only (`yarn bench:editor`); the normal test run never picks it up.
export default mergeConfig(
  viteConfig,
  defineConfig({
    // The results table is console output, shown even when the run passes.
    test: {
      include: ['bench/**/*.bench.{js,jsx}'],
      environment: 'jsdom',
      testTimeout: 120_000,
      silent: false,
    },
  }),
)
