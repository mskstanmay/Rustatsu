// The password screen. Rust refuses every other command until the password is right.

import { button, errorText, h, invoke } from './core.js';

/** Resolves once the app may be used. */
export async function passLock() {
  const { locked } = await invoke('lock_state');
  if (!locked) return;
  const nav = document.getElementById('nav');
  nav.inert = true;
  await new Promise((resolve) => {
    const input = h('input', { type: 'password', 'aria-label': 'Password', placeholder: 'Password', autocomplete: 'off', required: true });
    const problem = h('p', { class: 'danger-text', role: 'alert' });
    const submit = button('Unlock', null, { kind: 'primary' });
    const screen = h('div', { id: 'lock' }, h('form', { class: 'stack', onsubmit: async (e) => {
      e.preventDefault();
      submit.disabled = true;
      problem.textContent = '';
      try {
        await invoke('unlock', { password: input.value });
        screen.remove();
        resolve();
      } catch (err) {
        problem.textContent = errorText(err);
        submit.disabled = false;
        input.select();
      }
    } }, h('h1', { text: 'Rustatsu is locked' }), input, submit, problem));
    document.body.append(screen);
    input.focus();
  });
  nav.inert = false;
}
