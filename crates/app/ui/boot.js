// Loaded before app.js (as a classic script) so that failures while loading the
// main module still reach the Rust log. Uses Tauri's internal IPC, which exists even
// when the `window.__TAURI__` global does not.
(function () {
  const ipc = window.__TAURI_INTERNALS__;
  const log = (level, message) => ipc && ipc.invoke('frontend_log', { level, message: String(message) }).catch(() => {});
  window.addEventListener('error', (e) => log('error', `${e.message} (${e.filename}:${e.lineno})`));
  document.addEventListener('securitypolicyviolation', (e) => log('error', `CSP blocked ${e.blockedURI} (${e.violatedDirective})`));
  window.addEventListener('unhandledrejection', (e) => log('error', `unhandled: ${e.reason}`));
  log('info', `boot: ipc=${typeof ipc} __TAURI__=${typeof window.__TAURI__}`);
})();
