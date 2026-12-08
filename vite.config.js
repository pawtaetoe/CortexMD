import { defineConfig } from 'vite'
import { configDefaults } from 'vitest/config'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// Agent worktrees under .claude/ hold their own copies of the app.
const WORKTREES = '**/.claude/**'

// The public-link web view (docs/06 §10, Web View): its own entry, served by the server's
// public listener with every asset under /s/_assets/.
// - No inlined assets: the page's CSP allows files from its own origin only.
const webview = {
  base: '/s/_assets/',
  build: {
    outDir: 'dist-webview',
    assetsDir: '',
    assetsInlineLimit: 0,
    rollupOptions: { input: 'webview.html' },
  },
}

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss()],
  // Tauri expects a fixed dev port and must see Rust-side errors.
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: [WORKTREES] } },
  test: {
    environment: 'node',
    exclude: [...configDefaults.exclude, WORKTREES],
    // A worker per core ran out of memory with several agent runs at once.
    maxWorkers: '25%',
  },
  ...(mode === 'webview' ? webview : {}),
}))
