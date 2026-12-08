import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import 'katex/dist/katex.min.css'
import './webview.css'
import { LinkApi, linkOf } from './linkApi.js'
import { LinkIdentity } from './linkIdentity.js'
import { LinkView } from './LinkView.jsx'

const link = linkOf(window.location.pathname)

createRoot(document.getElementById('root')).render(
  <StrictMode>
    <LinkView
      api={link ? new LinkApi(link) : null}
      identity={link ? new LinkIdentity(link) : null}
    />
  </StrictMode>,
)
