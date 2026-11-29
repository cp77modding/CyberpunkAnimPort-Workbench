import React from 'react'
import ReactDOM from 'react-dom/client'
import App from './App.jsx'
import './index.css'

// dev only, ?mock: the backend's real answers from ui_data.json (cargo test dump_ui_data), so the screens can be
// clicked through in a browser
async function mockBackend() {
  if (!import.meta.env.DEV || !location.search.includes('mock')) return
  const data = await (await fetch('/ui_data.json')).json()
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => 0,
    invoke: async (cmd, args) => {
      console.log('[mock] invoke', cmd, JSON.stringify(args || {}))
      // ?mock&slow: each answer takes as long as the real one can, to see the waiting states
      if (location.search.includes('slow')) await new Promise(r => setTimeout(r, 2000))
      if (cmd in data) return data[cmd]
      if (cmd === 'set_source') return ''
      return null
    },
  }
}

mockBackend().then(() =>
  ReactDOM.createRoot(document.getElementById('root')).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  ),
)
