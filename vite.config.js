import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Tauri expects a fixed dev port and must see Rust-side errors.
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  test: { environment: 'node' },
})
