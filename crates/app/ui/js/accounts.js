// Accounts the user connects: reading trackers, library sync and Discord.

import { DEVICE, action, askConfirm, button, field, h, invoke, isAndroid, plural, settingInput, settingToggle, timeAgo, toast } from './core.js';

export async function accountSections(app) {
  const [trackers, sync] = await Promise.all([trackerSection(), syncSection()]);
  // It talks to the Discord program on the same computer, which phones do not have.
  return isAndroid ? [trackers, sync] : [trackers, sync, discordSection(app)];
}

// ---------- trackers ----------

async function trackerSection() {
  const list = h('div', { class: 'accounts' });
  async function render() {
    list.replaceChildren(...(await invoke('tracker_accounts')).map((a) => trackerAccount(a, render)));
  }
  await render();
  return h('section', { class: 'settings' }, h('h2', { text: 'Reading trackers' }),
    h('p', { class: 'muted', text: 'Connect a list you keep on one of these websites. Titles you link on their page then report the chapter you are reading.' }), list);
}

function trackerAccount(a, render) {
  const head = (text, ...actions) => h('div', { class: 'account-head' },
    h('div', { class: 'grow' }, h('h3', { text: a.title }), h('p', { class: 'muted', text })), actions);
  if (a.authorized) {
    return h('div', { class: 'account-box' }, head(`Connected as ${a.userName || 'you'}`, button('Log out', action(async () => {
      await invoke('tracker_log_out', { service: a.service });
      await render();
    }))));
  }
  return h('div', { class: 'account-box' }, a.registrationUrl ? websiteLogin(a, head, render) : passwordLogin(a, head, render));
}

/** The user's own app registration, then a login in their web browser. */
function websiteLogin(a, head, render) {
  const id = h('input', { type: 'text', value: a.clientId || '', autocomplete: 'off', spellcheck: 'false' });
  const secret = h('input', { type: 'password', placeholder: a.hasSecret ? 'Saved' : a.service === 'mal' ? 'Only if you were given one' : '', autocomplete: 'off' });
  const setup = h('form', { class: 'stack', hidden: true, onsubmit: (e) => { e.preventDefault(); connect.click(); } },
    h('ol', { class: 'steps' },
      h('li', {}, 'Register an app on ', h('button', { type: 'button', class: 'link', text: `${a.title}’s website`, onclick: action(() => invoke('open_external', { url: a.registrationUrl })) }), '. Any name will do.'),
      h('li', {}, 'As redirect address enter ', h('code', { text: a.redirectUri }), ' ', button('Copy', action(async () => {
        await navigator.clipboard.writeText(a.redirectUri);
        toast('Address copied');
      }), { type: 'button', kind: 'quiet' })),
      h('li', { text: 'Copy what the website shows you into these fields.' })),
    field('Client ID', null, id), field('Client secret', null, secret));
  const waiting = h('div', { class: 'note', hidden: true }, h('p', { text: 'Finish the login in your web browser. This page continues by itself.' }),
    button('Cancel', () => invoke('tracker_cancel_login'), { type: 'button' }));
  const connect = button('Log in', action(async () => {
    if (setup.hidden) {
      setup.hidden = false;
      (id.value ? secret : id).focus();
      if (!a.clientId) return;
    }
    if (!id.value.trim()) {
      id.focus();
      toast('Enter the client ID first');
      return;
    }
    await invoke('tracker_set_client', { service: a.service, clientId: id.value, secret: secret.value });
    waiting.hidden = false;
    try {
      const user = await invoke('tracker_connect', { service: a.service });
      toast(`${a.title}: logged in as ${user.name}`);
      await render();
    } finally {
      waiting.hidden = true;
    }
  }));
  return [head('Needs a free app registration of your own.', connect), waiting, setup];
}

function passwordLogin(a, head, render) {
  const name = h('input', { type: 'text', autocomplete: 'off', required: true });
  const password = h('input', { type: 'password', autocomplete: 'off', required: true });
  const submit = button('Log in', null, { kind: 'primary' });
  const form = h('form', { class: 'stack', hidden: true, onsubmit: async (e) => {
    e.preventDefault();
    submit.disabled = true;
    try {
      const user = await invoke('tracker_log_in', { service: a.service, name: name.value, password: password.value });
      toast(`${a.title}: logged in as ${user.name}`);
      await render();
    } catch (err) {
      toast(String(err), 6000);
    } finally {
      password.value = '';
      submit.disabled = false;
    }
  } }, field('Email or name', null, name), field('Password', 'Used once to log in, not stored.', password), h('div', { class: 'actions end' }, submit));
  const open = button('Log in', () => { form.hidden = false; open.hidden = true; name.focus(); });
  return [head('Logs in with your name and password.', open), form];
}

// ---------- sync ----------

async function syncSection() {
  const body = h('div');
  async function render() {
    const s = await invoke('sync_state');
    body.replaceChildren(...(s.connected ? connected(s) : [login(s)]));
  }
  const connected = (s) => [
    h('p', { text: `Connected to ${s.address} as ${s.email}. Last sync: ${timeAgo(s.lastSync)}.` }),
    h('div', { class: 'actions' },
      button('Sync now', action(async () => {
        const count = await invoke('sync_now').finally(render);
        toast(count ? `Synced, ${plural(count, 'entry', 'entries')} received` : 'Synced');
      }), { kind: 'primary', iconName: 'refresh' }),
      button('Disconnect', action(async () => {
        if (!await askConfirm('Disconnect from the sync server?', `Your library stays on ${DEVICE} and on the server. They are no longer kept the same.`, 'Disconnect')) return;
        await invoke('sync_disconnect');
        await render();
      })))];
  const login = (s) => {
    const address = h('input', { type: 'text', value: s.address || 'https://sync.kotatsu.app', required: true, spellcheck: 'false' });
    const email = h('input', { type: 'text', value: s.email || '', inputmode: 'email', autocomplete: 'off', required: true });
    const password = h('input', { type: 'password', autocomplete: 'off', required: true });
    const submit = button('Connect', null, { kind: 'primary' });
    return h('form', { class: 'stack', onsubmit: async (e) => {
      e.preventDefault();
      submit.disabled = true;
      try {
        if (/^http:\/\/(?!localhost|127\.)/i.test(address.value.trim())
          && !await askConfirm('Send your password unprotected?', 'This address starts with http://, so others on the network can read your password. Use https:// if the server offers it.', 'Connect anyway')) return;
        await invoke('sync_connect', { address: address.value, email: email.value, password: password.value });
        await invoke('sync_now').then(() => toast('Connected and synced'), (err) => toast(String(err), 6000));
        await render();
      } catch (err) {
        toast(String(err), 6000);
      } finally {
        password.value = '';
        submit.disabled = false;
      }
    } },
    field('Server address', 'Kotatsu’s public server may be gone. A server of your own works too.', address), field('Email', null, email),
    field('Password', 'Used once to log in, not stored. New addresses get an account on servers that allow it.', password),
    h('div', { class: 'actions end' }, submit));
  };
  await render();
  return h('section', { class: 'settings' }, h('h2', { text: 'Library sync' }),
    h('p', { class: 'muted', text: 'Keeps favourites and reading history the same in Rustatsu and Kotatsu, through a Kotatsu sync server. Syncs every hour while the app is open.' }), body);
}

// ---------- Discord ----------

function discordSection(app) {
  return h('section', { class: 'settings' }, h('h2', { text: 'Discord status' }),
    h('p', { class: 'muted' }, 'Shows the title and chapter you are reading to people who see your Discord profile. It needs an application ID, which you get for free from ',
      h('button', { class: 'link', text: 'Discord’s developer page', onclick: action(() => invoke('open_external', { url: 'https://discord.com/developers/applications' })) }), '. The name of that application is what others see.'),
    field('Show what I am reading', 'Only while the reader and the Discord app are open.', settingToggle(app, 'discord_rpc', false)),
    field('Application ID', null, settingInput(app, 'discord_app_id', { inputmode: 'numeric', placeholder: 'Numbers only' })),
    field('Leave 18+ titles out', null, settingToggle(app, 'discord_rpc_skip_nsfw', true)));
}
