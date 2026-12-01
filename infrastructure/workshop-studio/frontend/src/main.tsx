import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '@fontsource-variable/bricolage-grotesque'
import '@fontsource-variable/jetbrains-mono'
import './styles/tokens.css'
import './styles/base.css'
import './styles/layout.css'
import { createBackend } from './api/client'
import { StudioProvider } from './lib/studio'
import { ToastProvider } from './components/Toast'
import { App } from './App'
import { Stage } from './screens/stage/Stage'
import { parseHash, useRoute } from './lib/router'

/** The audience screen is its own page: none of the app's chrome, keys or redirects are mounted there. */
function Root() {
  return useRoute().name === 'stage' ? <Stage /> : <App />
}

async function boot() {
  // before anything is drawn: the audience screen sizes its text from its own window, and a picture that measures
  // its room on the first render must measure with that size
  if (parseHash(window.location.hash).name === 'stage') document.documentElement.setAttribute('data-stage', '')
  const backend = await createBackend()
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <ToastProvider>
        <StudioProvider backend={backend}>
          <Root />
        </StudioProvider>
      </ToastProvider>
    </StrictMode>,
  )
}
void boot()
