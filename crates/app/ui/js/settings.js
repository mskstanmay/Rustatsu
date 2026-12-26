// Preferences, source settings, backups.

import {
  DEVICE, PLACES, action, applyTheme, button, bytes, dialog, errorBox, errorText, field, h, holdButton, iconButton, invoke, isAndroid, listen, loadPrefs, loadSettings, loadSources,
  pickFolder, plural, prefs, saveSetting, settingChoice, settingInput, settingToggle, state, toast,
} from './core.js';
import { accountSections } from './accounts.js';
import { APP_KEYS, READER_KEYS, keyList } from './help.js';
import { plain } from './match.js';
import { updateSection } from './update.js';

function choice(key, options, onchange) {
  return h('select', { value: String(prefs.get(key)), onchange: (e) => { prefs.set(key, e.target.value); onchange?.(); } },
    options.map(([v, t]) => h('option', { value: v, text: t })));
}
const toggle = (key, onchange) => h('input', { type: 'checkbox', checked: prefs.get(key), onchange: (e) => { prefs.set(key, e.target.checked); onchange?.(); } });
const range = (key, attrs, onchange) => h('input', { type: 'range', ...attrs, value: prefs.get(key), oninput: (e) => { prefs.set(key, Number(e.target.value)); onchange?.(); } });
const section = (title, ...content) => h('section', { class: 'settings' }, h('h2', { text: title }), content);
const note = (text) => h('p', { class: 'muted', text });

const TABS = {
  '': ['General', general], reader: ['Reader', readerPage], data: ['Files and backup', dataPage], network: ['Sources and network', networkPage],
  accounts: ['Accounts', accountSections],
};

export async function viewSettings(root, page = '') {
  const [, build] = TABS[page] || TABS[''];
  const app = await loadSettings();
  const find = h('input', { type: 'search', placeholder: 'Find a setting', 'aria-label': 'Find a setting' });
  const tabs = h('div', { class: 'tabs' }, Object.entries(TABS).map(([path, [label]]) =>
    h('a', { href: `#/settings${path && `/${path}`}`, 'aria-current': path === page ? 'page' : null, text: label })));
  const body = h('div', {}, await build(app));
  const found = h('div', { hidden: true });
  root.append(h('header', { class: 'head' }, h('h1', { text: 'Settings' }), h('div', { class: 'search' }, find)), tabs, body, found);

  let run = 0;
  find.addEventListener('input', async () => {
    run += 1;
    const mine = run;
    const query = find.value.trim();
    tabs.hidden = body.hidden = !!query;
    found.hidden = !query;
    // The other pages show the values as they are now, so what was changed in the results is seen on the page as well.
    if (!query) {
      const now = await build(app);
      if (mine === run) body.replaceChildren(...now);
      return;
    }
    const pages = await Promise.all(Object.entries(TABS).map(async ([path, [label, make]]) => [path, label, (await make(app)).flat(Infinity)]));
    if (mine !== run) return;
    found.replaceChildren(...pages.flatMap(([path, label, sections]) => matching(sections, query).map((el) => {
      el.querySelector('h2').append(h('small', {}, h('a', { href: `#/settings${path && `/${path}`}`, text: label })));
      return el;
    })));
    if (!found.children.length) found.append(h('p', { class: 'muted', text: 'No setting matches. Try another word.' }));
  });
}

/** The sections with the words of `query`. Settings that do not have them are left out, unless the heading does. */
function matching(sections, query) {
  const words = plain(query).split(' ');
  const has = (el) => { const text = plain(el.textContent); return words.every((w) => text.includes(w)); };
  return sections.filter((section) => {
    if (!section?.querySelector || !has(section)) return false;
    const heading = section.querySelector('h2');
    if (!heading || has(heading)) return !!heading;
    const fields = [...section.querySelectorAll('.field')].filter((f) => !f.parentElement.closest('.field'));
    if (fields.some(has)) fields.forEach((f) => { f.hidden = !has(f); });
    return true;
  });
}

async function general(app) {
  const lock = await invoke('lock_state');
  return [
    section('Appearance',
      field('Theme', null, choice('theme', [['system', 'Same as the system'], ['dark', 'Dark'], ['black', 'Black'], ['light', 'Light']], applyTheme)),
      field('Show titles as', null, choice('listMode', [['grid', 'Covers'], ['list', 'List with genres']], applyTheme)),
      field('Size of covers', null, range('gridSize', { min: 96, max: 260, step: 4 }, applyTheme))),
    section('Library',
      field('Show the category “All”', 'With the titles of all categories that are not hidden there.', toggle('showAll')),
      field('Offer similar titles', 'As “More like this” on the page of a title.', toggle('related')),
      field('Estimate the reading time', null, toggle('readingTime'))),
    section('New chapters',
      field('Check library titles automatically', 'While the app is open.', toggle('autoCheck')),
      field('How often', null, choice('checkEvery', [['1', 'Every hour'], ['3', 'Every 3 hours'], ['6', 'Every 6 hours'], ['12', 'Every 12 hours'], ['24', 'Every day']])),
      field('Do not check 18+ titles', null, settingToggle(app, 'tracker_no_nsfw', false)),
      field('Download new chapters', null, settingChoice(app, 'tracker_download', [['DISABLED', 'Never'], ['DOWNLOADED', 'Of titles I have downloads of']])),
      // Notifications come to Android together with the work in the background.
      isAndroid ? null : [field('Show a notification for new chapters', null, settingToggle(app, 'notify_chapters', true)),
        field('Leave 18+ titles out of notifications', null, settingToggle(app, 'notify_hide_adult', false)),
        field('Show a notification when downloads finish', 'Only while you are using another window.', settingToggle(app, 'notify_downloads', true))]),
    section('Suggestions',
      field('Look for titles I may like', 'Every six hours, from the genres you read. They appear under ' + PLACES.sources + '.', settingToggle(app, 'suggestions', false)),
      field('Leave 18+ titles out of suggestions', null, settingToggle(app, 'suggestions_exclude_nsfw', true)),
      field('Genres to leave out', 'Separated by commas.', settingInput(app, 'suggestions_exclude_tags', { placeholder: 'Horror, Sports' })),
      isAndroid ? null : field('Show a notification for a suggestion', null, settingToggle(app, 'suggestions_notifications', false))),
    privacy(app, lock), await updateSection(app), about(),
  ];
}

function readerPage() {
  return [
    section('Layout',
      note('Long strips are recognised and scroll as one column. You can change the layout and colours of each title in the reader.'),
      field('Layout for other titles', null, choice('pagedMode', [['ltr', 'Pages, left to right'], ['rtl', 'Pages, right to left'], ['webtoon', 'Always one column']])),
      field('Page size', null, choice('fit', [['screen', 'Fit the window'], ['width', 'Fit the width'], ['height', 'Fit the height'], ['original', 'Original size']])),
      field('Two pages side by side', null, choice('doublePages', [['off', 'Never'], ['pairs', 'In wide windows'], ['cover', 'In wide windows, first page alone']])),
      field('Cut off empty borders', 'Only of single pages, not in a column.', toggle('crop')),
      field('Space between pages in a column', null, toggle('stripGaps')),
      field('Background', null, choice('readerBackground', [['black', 'Black'], ['dark', 'Dark grey'], ['gray', 'Grey'], ['light', 'Light grey'], ['white', 'White']]))),
    section('While reading',
      field('Show page number and time', 'In the corner, when the bars are hidden.', toggle('readerInfo')),
      field('Open in full screen', null, toggle('readerFullscreen')),
      isAndroid ? field('Turn pages with the volume keys', 'Only in the reader.', toggle('volumeKeys')) : null,
      // WebKit on Linux has no way to ask for it.
      isAndroid || 'wakeLock' in navigator ? field('Keep the screen on', null, toggle('keepAwake')) : null),
    isAndroid ? null : keys(),
  ].filter(Boolean);
}

/** Shows a path that wraps after its folders, not inside a name. */
const setPath = (el, path) => el.replaceChildren(...path.match(/[^\\/]*[\\/]?/g).flatMap((part) => [part, h('wbr')]));
const openFolder = (path) => action(() => invoke('open_folder', { path: path() }));

function folderPath(path) {
  const el = h('span', { class: 'path' });
  setPath(el, path);
  return el;
}

/** A folder setting: the full path, with buttons to open and change it. `fallback` is the folder used without one, or null. */
function folderSetting(app, key, label, hint, fallback) {
  const where = h('span', { class: 'path' });
  const open = button('Open folder', openFolder(() => app[key] || fallback), { kind: 'quiet', iconName: 'folder' });
  const reset = button(fallback ? 'Use default' : 'Ask every time', action(() => set(null)), { kind: 'quiet' });
  const show = () => {
    setPath(where, app[key] || fallback || 'Rustatsu asks every time');
    where.classList.toggle('muted', !app[key] && !fallback);
    open.hidden = !app[key] && !fallback;
    reset.hidden = !app[key];
  };
  // `saveSetting` also updates `app`.
  const set = async (value) => { await saveSetting(key, value); show(); };
  show();
  return h('div', { class: 'field folder' },
    h('div', { class: 'folder-head' }, h('span', { class: 'field-label', text: label }), open),
    h('div', { class: 'folder-box' }, where, reset, button('Change', action(async () => {
      const dir = await pickFolder(label, app[key] || fallback);
      if (dir) await set(dir);
    }))),
    hint ? h('p', { class: 'muted', text: hint }) : null);
}

async function dataPage(app) {
  const folders = await invoke('default_folders');
  return [
    section('Downloads',
      // The app has a folder of its own on Android, and there is no way to pick another one.
      isAndroid ? null : folderSetting(app, 'local_storage', 'Folder for downloads', 'If you change it, what is downloaded already stays where it is and can still be read.', folders.downloads),
      isAndroid ? null : folderSetting(app, 'pages_dir', 'Folder for saved pages', null, null),
      field('Delete downloaded chapters after reading', 'All before the one you are reading.', settingToggle(app, 'chapters_clear_auto', false))),
    isAndroid ? null : comicFolders(app), backup(), autoBackup(app, folders.backups), storage(),
  ].filter(Boolean);
}

function comicFolders(app) {
  const list = h('div', { class: 'folder-list' });
  let dirs = [];
  try { dirs = JSON.parse(app.local_manga_dirs || '[]'); } catch { /* start over */ }
  const save = async () => { await saveSetting('local_manga_dirs', dirs.length ? JSON.stringify(dirs) : null); draw(); };
  const draw = () => list.replaceChildren(...dirs.map((dir) => h('div', { class: 'folder-box' }, folderPath(dir),
    iconButton('folder', `Open ${dir}`, openFolder(() => dir)),
    iconButton('close', `Stop reading from ${dir}`, action(async () => { dirs = dirs.filter((d) => d !== dir); await save(); })))));
  draw();
  return section('Folders with your comics',
    note('Every .cbz or .zip file and every folder directly inside is one title. Rustatsu only reads them and never changes or deletes them.'), list,
    h('div', { class: 'actions' }, button('Add a folder', action(async () => {
      const dir = await pickFolder('Folder with your comics');
      if (!dir || dirs.includes(dir)) return;
      dirs.push(dir);
      await save();
      toast(`Its titles are under Downloads, “On ${DEVICE}”.`);
    }))));
}

function autoBackup(app, folder) {
  const days = [['7', 'Every week'], ['0.25', 'Every 6 hours'], ['1', 'Every day'], ['2', 'Every 2 days'], ['14', 'Every 2 weeks'], ['30', 'Every month']];
  return section('Automatic backup',
    field('Make backups automatically', 'While the app is open.', settingToggle(app, 'backup_periodic', false)),
    field('How often', null, settingChoice(app, 'backup_periodic_freq', days)),
    field('How many to keep', 'Older ones made by the app are deleted.', settingChoice(app, 'backup_periodic_count', [['10', '10'], ['3', '3'], ['5', '5'], ['30', '30'], ['0', 'All']])),
    isAndroid ? note('Android keeps them in the app’s own storage, where they are lost if you uninstall Rustatsu. Export a backup from time to time.')
      : folderSetting(app, 'backup_periodic_output', 'Folder for automatic backups', null, folder),
    h('div', { class: 'actions' }, button('Make one now', action(async () => {
      const path = await invoke('auto_backup', { now: true });
      toast(isAndroid ? 'Backup made' : `Saved to ${path}`, 6000);
    }))));
}

async function networkPage(app) {
  const [sources, network] = await Promise.all([loadSources(), invoke('network_settings')]);
  return [
    sourceSettings(sources),
    section('When a source does not answer',
      field('Try its other addresses', 'Some websites have several. The one that works is kept.', settingToggle(app, 'mirror_switching', false))),
    connection(network),
    section('Images',
      field('Load images through a service', 'It makes them smaller, which helps on slow connections, but it sees which images you load.',
        settingChoice(app, 'images_proxy', [['', 'No, straight from the website'], ['WSRV', 'wsrv.nl'], ['ZERO_MS', '0ms.dev']]))),
    section('Website sessions',
      note('Forgets logins and passed checks of all websites.'),
      h('div', { class: 'actions' }, holdButton(button('Clear cookies'), {
        title: 'Clear cookies?', text: 'You will be logged out of every website you logged in to here.', confirm: 'Clear cookies',
      }, async () => {
        await invoke('clear_cookies');
        toast('Cookies cleared');
      }))),
  ];
}

function connection(now) {
  const kind = h('select', { value: now.proxy }, [['', 'As in the system'], ['HTTP', 'HTTP'], ['SOCKS', 'SOCKS 5']].map(([v, t]) => h('option', { value: v, text: t })));
  const address = h('input', { type: 'text', value: now.address, placeholder: 'proxy.example', autocomplete: 'off', spellcheck: 'false' });
  const port = h('input', { type: 'number', value: now.port, min: 1, max: 65535, placeholder: '8080' });
  const login = h('input', { type: 'text', value: now.login, autocomplete: 'off', spellcheck: 'false' });
  const password = h('input', { type: 'password', placeholder: now.hasPassword ? 'Saved' : '', autocomplete: 'off' });
  const dns = h('select', { value: now.dns }, [['', 'As in the system'], ['GOOGLE', 'Google'], ['CLOUDFLARE', 'Cloudflare'], ['ADGUARD', 'AdGuard'], ['ZERO_MS', '0ms.dev']].map(([v, t]) => h('option', { value: v, text: t })));
  const own = h('div', {}, field('Address', null, address), field('Port', null, port), field('User name', 'Only if the proxy asks for one.', login), field('Password', null, password));
  const update = () => { own.hidden = !kind.value; };
  kind.addEventListener('change', update);
  update();
  const save = async () => {
    await invoke('set_network_settings', { settings: { proxy: kind.value, address: address.value, port: port.value, login: login.value,
      password: password.value || null, dns: dns.value } });
  };
  return h('form', { class: 'settings', onsubmit: (e) => e.preventDefault() }, h('h2', { text: 'Connection' }),
    field('Proxy', null, kind), own,
    field('Look up addresses with', 'Encrypted, so your provider does not see or change them.', dns),
    h('div', { class: 'actions' },
      button('Save', action(async () => { await save(); toast(isAndroid ? 'Saved' : 'Saved. Website windows follow after a restart.', 5000); }), { kind: 'primary', type: 'submit' }),
      button('Save and test', action(async () => { await save(); await invoke('test_connection'); toast('The connection works'); }), { type: 'button' })));
}

/** Asks for the old and new password; `remove` asks for the old one only. */
function passwordDialog(lock, remove) {
  const title = remove ? 'Remove the password' : lock.enabled ? 'Change the password' : 'Set a password';
  return dialog(title, (close) => {
    const input = (label) => h('input', { type: 'password', 'aria-label': label, placeholder: label, autocomplete: 'off', required: true });
    const current = input('Current password');
    const first = input('New password');
    const second = input('New password again');
    const problem = h('p', { class: 'danger-text', role: 'alert' });
    const submit = button(remove ? 'Remove password' : 'Save password', null, { kind: 'primary' });
    return h('form', { class: 'stack', onsubmit: async (e) => {
      e.preventDefault();
      if (!remove && first.value !== second.value) {
        problem.textContent = 'The two new passwords are not the same.';
        return;
      }
      submit.disabled = true;
      try {
        await invoke('set_lock_password', { current: current.value, password: remove ? null : first.value });
        close(true);
      } catch (err) {
        problem.textContent = errorText(err);
        submit.disabled = false;
      }
    } }, lock.enabled ? current : null, remove ? null : [first, second, h('p', { class: 'muted', text: 'There is no way to reset a forgotten password in the app.' })], problem,
    h('div', { class: 'actions end' }, button('Cancel', () => close(false), { type: 'button' }), submit));
  });
}

function privacy(app, lock) {
  const change = (remove) => action(async () => {
    if (!await passwordDialog(lock, remove)) return;
    toast(remove ? 'Password removed' : 'Password saved');
    window.dispatchEvent(new HashChangeEvent('hashchange'));
  });
  return h('section', { class: 'settings' }, h('h2', { text: 'Privacy' }),
    field('Read without history', 'Nothing you read or search is remembered while this is on.', settingToggle(app, 'incognito', false)),
    field('18+ titles', null, settingChoice(app, 'incognito_nsfw', [['ASK', 'Ask whether to keep history'], ['ENABLED', 'Never keep history'], ['DISABLED', 'Keep history as usual']])),
    field('Hide 18+ sources and titles', 'Everywhere except in your library and history.', settingToggle(app, 'no_nsfw', false)),
    field('Count reading time', `Shown under History. The numbers stay on ${DEVICE} and in your backups.`, settingToggle(app, 'stats_on', false)),
    h('p', { class: 'muted', text: lock.enabled
      ? 'Rustatsu asks for your password when it starts.'
      : 'With a password, Rustatsu asks for it when it starts.' }),
    h('p', { class: 'muted', text: 'This keeps other people out of the app. It does not encrypt the library file or downloaded chapters.' }),
    h('div', { class: 'actions' }, button(lock.enabled ? 'Change password' : 'Set a password', change(false)),
      lock.enabled ? [button('Lock now', action(async () => { await invoke('lock_now'); location.reload(); })), button('Remove password', change(true))] : null));
}

function sourceSettings(sources) {
  const labels = { domain: 'Website address', user_agent: 'User agent' };
  const panel = h('div');
  const select = h('select', { 'aria-label': 'Source' }, h('option', { value: '', text: 'Choose a source' }),
    [...sources].sort((a, b) => a.title.localeCompare(b.title)).map((s) => h('option', { value: s.name, text: s.title })));
  select.addEventListener('change', async () => {
    panel.replaceChildren();
    const source = select.value;
    if (!source) return;
    try {
      const settings = await invoke('source_settings', { source });
      if (select.value !== source) return;
      panel.replaceChildren(...settings.map(({ key, value, defaultValue }) => {
        const input = h('input', { type: 'text', value: value ?? defaultValue ?? '', placeholder: defaultValue || '' });
        const save = (v) => action(async () => {
          const next = v === undefined ? input.value.trim() || null : v;
          await invoke('set_source_setting', { source, key, value: next === defaultValue ? null : next });
          if (next == null) input.value = defaultValue || '';
          toast('Saved');
        });
        return h('div', { class: 'field inline' }, field(labels[key] || key.replace(/_/g, ' '), null, input),
          button('Save', save(), { kind: 'primary' }), button('Reset', save(null)));
      }));
      if (!settings.length) panel.append(h('p', { class: 'muted', text: 'This source has nothing to adjust.' }));
    } catch (e) {
      panel.replaceChildren(errorBox(e));
    }
  });
  return h('section', { class: 'settings' }, h('h2', { text: 'Sources' }),
    h('p', { class: 'muted', text: 'When a website moves to a new address, enter it here.' }), field('Source', null, select), panel);
}

const IMPORTING = {
  categories: 'Categories', favourites: 'Library titles', history: 'History', bookmarks: 'Bookmarks', sources: 'Sources', settings: 'Settings',
  reader_grid: 'Settings', rustatsu_source_settings: 'Source settings', scrobbling: 'Tracker links', statistics: 'Reading time',
  saved_filters: 'Saved filters', rustatsu_title_settings: 'Title settings', rustatsu_app_settings: 'Settings',
};

/** Imports a backup file and shows in `result` how far it is, then what came in. */
async function importBackup(path, result) {
  const step = h('span', { text: 'Reading the file…' });
  const percent = h('span');
  const fill = h('div');
  const bar = h('div', { class: 'progress', role: 'progressbar', 'aria-label': 'Import', 'aria-valuemin': 0, 'aria-valuemax': 100 }, fill);
  result.replaceChildren(h('div', { class: 'import' }, h('p', { class: 'path', text: `Importing ${path.split(/[\\/]/).pop()}` }), bar,
    h('p', { class: 'muted import-step' }, step, percent)));
  const stop = await listen('backup-import', ({ payload: p }) => {
    const value = p.total ? Math.floor((p.done / p.total) * 100) : 100;
    fill.style.width = `${value}%`;
    bar.setAttribute('aria-valuenow', value);
    step.textContent = IMPORTING[p.section];
    percent.textContent = `${value} %`;
  });
  try {
    const r = await invoke('import_backup', { path });
    await loadSettings();
    await loadPrefs();
    state.overrides = await invoke('title_overrides');
    result.replaceChildren(h('div', { class: 'import', role: 'status' },
      h('p', { class: 'import-done', text: 'Backup imported' }),
      h('p', { text: `${plural(r.favourites, 'library title')}, ${plural(r.history, 'history entry', 'history entries')}, ${plural(r.categories, 'category', 'categories')}, ${plural(r.bookmarks, 'bookmarked title')}, ${plural(r.statistics, 'reading session')}, ${plural(r.savedFilters, 'saved filter')} and ${plural(r.scrobbling, 'tracker link')}.` }),
      r.skippedSections.length ? h('p', { class: 'muted', text: `Not imported: ${r.skippedSections.join(', ')}.` }) : null),
    r.errors.length ? errorBox(`${plural(r.errors.length, 'record')} could not be read:\n${r.errors.slice(0, 10).join('\n')}`) : '');
  } catch (e) {
    result.replaceChildren(errorBox(e));
  } finally {
    stop();
  }
}

async function exportBackup(result) {
  const now = new Date();
  const day = [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((n) => String(n).padStart(2, '0')).join('-');
  const path = await invoke('pick_backup_target', { name: `rustatsu-${day}.bk.zip` });
  if (!path) return;
  result.replaceChildren(h('p', { class: 'muted', role: 'status', text: 'Saving the backup…' }));
  try {
    await invoke('export_backup', { path });
    if (isAndroid) {
      result.replaceChildren(h('p', { class: 'import-done', role: 'status', text: 'Backup saved' }));
      return;
    }
    result.replaceChildren(h('div', { class: 'field folder', role: 'status' },
      h('div', { class: 'folder-head' }, h('span', { class: 'import-done', text: 'Backup saved' }),
        button('Open folder', openFolder(() => path), { kind: 'quiet', iconName: 'folder' })),
      h('div', { class: 'folder-box' }, folderPath(path))));
  } catch (e) {
    result.replaceChildren(errorBox(e));
  }
}

function backup() {
  const result = h('div', { class: 'backup-result' });
  // One at a time: the result of one would replace the progress of the other.
  const run = (fn) => action(async () => {
    buttons.forEach((b) => { b.disabled = true; });
    try { await fn(); } finally { buttons.forEach((b) => { b.disabled = false; }); }
  });
  const buttons = [
    button('Import backup', run(async () => {
      const [path] = await invoke('pick_paths', { kind: 'backup', title: 'Choose a backup' });
      if (path) await importBackup(path, result);
    })),
    button('Export backup', run(() => exportBackup(result))),
  ];
  return section('Backup', note('Backups use Kotatsu’s format, so they work in both apps.'), h('div', { class: 'actions' }, buttons), result);
}

function storage() {
  const list = h('dl', { class: 'usage' });
  const refresh = async () => {
    const usage = await invoke('storage_usage');
    list.replaceChildren(...[['Covers and pages kept to load faster', usage.images], ['Downloads', usage.downloads], ['Library', usage.library]]
      .map(([label, n]) => h('div', {}, h('dt', { text: label }), h('dd', { text: bytes(n) }))));
  };
  refresh().catch((e) => list.replaceChildren(errorBox(e)));
  return section('Storage', list, h('div', { class: 'actions' },
    holdButton(button('Clear covers and pages'), {
      title: 'Clear stored images?', text: 'Covers and pages load again from their websites. Downloaded chapters are kept.', confirm: 'Clear images',
    }, async () => {
      await invoke('clear_image_cache');
      await refresh();
    }),
    holdButton(button('Delete chapters I have read'), {
      title: 'Delete read chapters?', text: 'Of every title, the downloaded chapters before the one you are reading will be removed from ' + DEVICE + '.', confirm: 'Delete chapters',
    }, async () => {
      const count = await invoke('delete_read_chapters', { mangaId: null });
      toast(count ? `${plural(count, 'chapter')} deleted` : 'There was nothing to delete');
      await refresh();
    }),
    button('Clear searches', action(async () => { prefs.set('searches', null); toast('Searches cleared'); }))));
}

const keys = () => section('Keys', h('h3', { text: 'In the reader' }), keyList(READER_KEYS), h('h3', { text: 'Everywhere else' }), keyList(APP_KEYS));

function about() {
  return section('About', note('Rustatsu is a Rust port of Kotatsu, free software under the GPL 3.0 licence. Fonts: Shippori Mincho and Zen Kaku Gothic New, SIL Open Font License.'));
}
