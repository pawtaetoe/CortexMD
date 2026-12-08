import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import 'katex/dist/katex.min.css'
import './webview.css'
import { loadCodec } from './codec.js'
import { LinkApi, linkOf } from './linkApi.js'
import { LinkIdentity } from './linkIdentity.js'
import { LinkView } from './LinkView.jsx'
import { LoadFailed, LoadingView } from './StatusPages.jsx'

const link = linkOf(window.location.pathname)
const root = createRoot(document.getElementById('root'))
const show = (view) => root.render(<StrictMode>{view}</StrictMode>)

// Pages are read and saved by the WASM codec, so it loads before the link opens.
function start() {
  show(<LoadingView />)
  loadCodec().then(
    () =>
      show(
        <LinkView
          api={link ? new LinkApi(link) : null}
          identity={link ? new LinkIdentity(link) : null}
        />,
      ),
    () => show(<LoadFailed onRetry={start} />),
  )
}

start()
