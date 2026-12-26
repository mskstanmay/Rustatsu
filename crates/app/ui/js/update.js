// New versions of the app itself. Rust downloads and installs them (update.rs); they start with the next launch.

import { action, button, field, h, icon, invoke, isAndroid, log, settingToggle, state, toast } from './core.js';

const PAUSE = 6 * 3600 * 1000;
const PAGE = 'https://github.com/mskstanmay/Rustatsu/releases/latest';
let checkedAt = -Infinity;

const restart = action(() => invoke('restart_app'));

/** Offers the restart in the navigation, where it does not get in the way of reading. */
function offerRestart(version) {
  const nav = document.getElementById('nav');
  if (document.querySelector('.update')) return;
  if (isAndroid) {
    document.querySelector('.top-search').after(button('Update', restart, { kind: 'update primary' }));
    return;
  }
  nav.querySelector('[data-nav=settings]').before(h('button', { type: 'button', class: 'update', title: `Version ${version} is ready. Restart to use it.`, onclick: restart },
    icon('renew'), h('span', { text: 'Restart to update' })));
}

/** Looks for a new version when the app starts and every few hours after that. */
export async function autoUpdate() {
  if ((state.settings.auto_update ?? 'true') !== 'true' || performance.now() - checkedAt < PAUSE) return;
  checkedAt = performance.now();
  if (!(await invoke('update_state')).supported) return;
  const version = await invoke('update_app');
  if (!version) return;
  log('info', `version ${version} is ready`);
  offerRestart(version);
  if (document.getElementById('reader').hidden) toast(`Rustatsu ${version} is ready. ${isAndroid ? 'Press “Update” at the top to install it.' : 'It starts the next time you open the app.'}`, 7000);
}

/** The section of the settings about the version. */
export async function updateSection(app) {
  const { version, supported, ready } = await invoke('update_state');
  const status = h('p', { class: 'muted', role: 'status' });
  const actions = h('div', { class: 'actions' });
  const show = (next) => {
    status.textContent = next ? `Version ${next} is ready. You are still using ${version}.` : `You are using version ${version}.`;
    actions.replaceChildren(next ? button(isAndroid ? 'Install now' : 'Restart now', restart, { kind: 'primary' }) : supported ? check : releases);
  };
  const releases = button('Open the download page', action(() => invoke('open_external', { url: PAGE })));
  const check = button('Check for a new version', action(async () => {
    status.textContent = 'Looking for a new version…';
    try {
      const next = await invoke('update_app');
      show(next);
      if (next) offerRestart(next);
      else status.textContent = `Version ${version} is the newest.`;
    } catch (e) {
      status.textContent = 'That did not work. You can also look on the download page.';
      actions.append(releases);
      throw e;
    }
  }));
  show(ready);
  return h('section', { class: 'settings' }, h('h2', { text: 'New versions' }),
    supported ? field('Update automatically', 'Rustatsu asks GitHub when it starts, and every six hours.', settingToggle(app, 'auto_update', true)) : null,
    status, actions);
}
