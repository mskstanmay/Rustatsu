// Runs inside the app's window (see run.mjs), which puts `const SETUP = {…};` in front of it.
// Every website window and every page of the app loads it too, so it only starts once, in the app.
(() => {
  if (window.top !== window || !/^(tauri:|https?:\/\/tauri\.localhost)/.test(location.href)) return;
  const say = (text) => window.__TAURI_INTERNALS__.invoke('frontend_log', { level: 'info', message: `SMOKE ${text}` });
  const invoke = (name, args) => window.__TAURI_INTERNALS__.invoke(name, args);
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
  const $ = (selector) => document.querySelector(selector);

  async function until(what, test, ms = 20000) {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) {
      const found = await test();
      if (found) return found;
    }
    throw new Error(`${what} did not happen. On screen: ${document.body.innerText.slice(0, 300)}`);
  }
  const check = (what, ok) => { if (!ok) throw new Error(what); };
  async function shot(name) {
    await sleep(700); // Until pictures and fonts are drawn.
    await say(`shot ${name}`);
    await sleep(2500); // The runner takes it from outside.
  }
  async function go(route, selector) {
    location.hash = route;
    await until(`${route} (${selector})`, () => location.hash === route && $(selector));
    await sleep(300);
    check(`${route} shows an error: ${$('#main .error')?.innerText}`, !$('#main .error'));
  }
  const press = (key) => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
  const pageShown = () => {
    const image = $('#reader .page:not(.pending):not(.failed) img');
    return image?.complete && image.naturalWidth > 0 && image;
  };
  const openChapter = async () => {
    await go('#/downloaded', '.local .chapter');
    $('.local').open = true;
    $('.local .chapter').click();
    return until('A page of the comic', pageShown);
  };

  const steps = {
    async 'the first start'() {
      await until('The welcome page', () => $('.view-library .welcome'));
      await shot('welcome');
    },
    async 'every page of the navigation'() {
      for (const name of ['search', 'history', 'updates', 'sources', 'downloads', 'settings']) {
        await go(`#/${name}`, `.view-${name} h1`);
        if (['search', 'sources', 'settings'].includes(name)) await shot(name);
      }
    },
    async 'adding a comic'() {
      const { imported, errors } = await invoke('import_local', { paths: [SETUP.comic] });
      check(`import: ${errors}`, imported.length === 1);
    },
    async 'reading it'() {
      const { prefs } = await import('/js/core.js');
      prefs.set('pagedMode', 'ltr');
      prefs.set('readerKnown', true);
      const image = await openChapter();
      check(`the page is ${image.naturalWidth} wide`, image.naturalWidth === SETUP.width);
      await shot('reader');
      press('ArrowRight');
      await until('Page 2', () => $('#reader .page[data-page="1"] img')?.complete);
      press('Escape');
      await until('The reader closing', () => $('#reader').hidden);
    },
    async 'cutting off empty borders'() {
      const { prefs } = await import('/js/core.js');
      prefs.set('crop', true);
      await openChapter();
      const image = await until('A page without borders', () => {
        const shown = pageShown();
        return shown && (shown.style.objectViewBox || shown.dataset.cropped) && shown;
      });
      await say(`cropped with ${image.dataset.cropped ? 'a canvas' : 'object-view-box'}`);
      await shot('cropped');
      press('Escape');
      prefs.set('crop', false);
    },
    async 'the library remembers it'() {
      const seen = await until('The history', async () => {
        const list = await invoke('history');
        return list.length && list;
      });
      check('one title was read', seen.length === 1);
      await go('#/history', '.view-history a[href^="#/manga/"]');
    },
    async 'the animations'() {
      await go('#/library', '.menu-wrap button');
      $('.menu-wrap button').click();
      await until('The menu', () => $('.menu button'));
      press('Escape');
      await until('The menu folding up', () => !$('.menu'));
      await go('#/settings/reader', '.field input[type=checkbox]');
      const toggle = $('.field input[type=checkbox]');
      toggle.click();
      await sleep(600);
      await shot('switch');
      toggle.click();
      await sleep(600);
    },
    async 'full screen'() {
      await invoke('set_fullscreen', { fullscreen: true });
      await sleep(1500);
      await invoke('set_fullscreen', { fullscreen: false });
      await sleep(1500);
    },
    // The website is a server of the runner. It sets the cookie of a passed check once its page has
    // tried what websites must not be able to do; the runner looks at the answers.
    async 'the window for websites'() {
      const result = await invoke('open_browser', { source: 'MANGAPILL', url: SETUP.site, login: false, challenge: true });
      check(`the session was not taken over: ${JSON.stringify(result)}`, result.passed && result.cookies > 0);
    },
  };

  async function run() {
    await say(`browser ${navigator.userAgent}`);
    for (const [name, step] of Object.entries(steps)) {
      await say(`step ${name}`);
      await step();
    }
    await say('passed');
  }
  const start = () => run().catch((e) => say(`failed ${e?.message || e}`));
  if (document.readyState === 'complete') start();
  else window.addEventListener('load', start);
})();
