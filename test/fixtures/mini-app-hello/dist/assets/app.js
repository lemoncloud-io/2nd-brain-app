// The mini app shows whether the host app's IPC is reachable from here. It should not be.
const ipc = document.getElementById('ipc')
const reachable = typeof window.__TAURI_INTERNALS__ !== 'undefined' || typeof window.api !== 'undefined'
ipc.textContent = reachable ? 'app IPC is visible (should not be)' : 'isolated from the app'
