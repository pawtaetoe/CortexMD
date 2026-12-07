import { defineConfig } from 'vite'
import { configDefaults } from 'vitest/config'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

// Agent worktrees under .claude/ hold their own copies of the app.
const WORKTREES = '**/.claude/**'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Tauri expects a fixed dev port and must see Rust-side errors.
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: [WORKTREES] } },
  test: { environment: 'node', exclude: [...configDefaults.exclude, WORKTREES] },
})
