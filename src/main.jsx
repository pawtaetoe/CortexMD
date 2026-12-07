import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import 'katex/dist/katex.min.css'
import './styles.css'
import { VaultSession } from './vault/VaultSession.jsx'

createRoot(document.getElementById('root')).render(
  <StrictMode>
    <VaultSession />
  </StrictMode>,
)
