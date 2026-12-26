// Starts the real app and uses it a little: every page, a comic with borders, the website window.
// No website is contacted and the library is a temporary one. Needs a debug build and a screen:
//
//   cargo build -p rustatsu-app
//   node crates/app/ui-tests/smoke/run.mjs [folder for screenshots]
//
// The DevTools protocol only exists on Windows, so the steps (page.js) run inside the page and
// report through the app's log. This way the same test works in WebKit on Linux and macOS.

import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

const TIME_LIMIT = 180000;
const here = path.dirname(fileURLToPath(import.meta.url));
const windows = process.platform === 'win32';
const program = path.resolve(here, '../../../../target/debug', windows ? 'rustatsu-app.exe' : 'rustatsu-app');
const shots = process.argv[2] && path.resolve(process.argv[2]);
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'rustatsu-smoke-'));

// ---------- a comic ----------

const [WIDTH, HEIGHT, BORDER] = [600, 900, 90];

function png(shade) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(zlib.crc32(body), body.length + 4);
    return out;
  };
  const rows = [];
  for (let y = 0; y < HEIGHT; y += 1) {
    const row = Buffer.alloc(WIDTH + 1, 255);
    row[0] = 0; // No filter.
    if (y >= BORDER && y < HEIGHT - BORDER) row.fill((y >> 5) % 2 ? shade : 30, BORDER + 1, WIDTH - BORDER + 1);
    rows.push(row);
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(WIDTH);
  head.writeUInt32BE(HEIGHT, 4);
  head[8] = 8; // Bits; the colour type 0 is grey.
  return Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), chunk('IHDR', head), chunk('IDAT', zlib.deflateSync(Buffer.concat(rows))), chunk('IEND', Buffer.alloc(0))]);
}

const comic = path.join(temp, 'Größe & Größer 漫画');
fs.mkdirSync(comic);
[90, 130, 170].forEach((shade, i) => fs.writeFileSync(path.join(comic, `${i + 1}.png`), png(shade)));

// ---------- a website ----------

let answers = null;
const site = http.createServer((request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1');
  if (url.pathname === '/done') {
    answers = Object.fromEntries(url.searchParams);
    response.setHeader('Set-Cookie', 'cf_clearance=smoke; Path=/; Max-Age=600');
    return response.end();
  }
  response.setHeader('Content-Type', 'text/html');
  return response.end(`<!DOCTYPE html><title>A website</title><h1>A website</h1><script>
    const image = () => new Promise((done) => {
      const el = new Image();
      el.onload = () => done('loaded');
      el.onerror = () => done('refused');
      setTimeout(() => done('refused'), 4000);
      el.src = '${windows ? 'http://rimg.localhost/' : 'rimg://localhost/'}' + encodeURIComponent('MANGAPILL|http://127.0.0.1:${site.address().port}/x.png');
    });
    const command = async () => {
      if (!window.__TAURI_INTERNALS__) return 'refused';
      const call = window.__TAURI_INTERNALS__.invoke('history').then(() => 'answered', () => 'refused');
      return Promise.race([call, new Promise((done) => setTimeout(() => done('refused'), 4000))]);
    };
    Promise.all([image(), command()]).then(([image, command]) => fetch('/done?image=' + image + '&command=' + command));
  </script>`);
});
await new Promise((done) => site.listen(0, '127.0.0.1', done));

// ---------- the app ----------

const setup = { comic, width: WIDTH, site: `http://127.0.0.1:${site.address().port}/` };
const script = path.join(temp, 'page.js');
fs.writeFileSync(script, `const SETUP = ${JSON.stringify(setup)};\n${fs.readFileSync(path.join(here, 'page.js'), 'utf8')}`);

function screenshot(name) {
  if (!shots || windows) return;
  fs.mkdirSync(shots, { recursive: true });
  const file = path.join(shots, `${name}.png`);
  try {
    if (process.platform === 'darwin') execFileSync('screencapture', ['-x', file]);
    else execFileSync('import', ['-window', 'root', file]); // ImageMagick
  } catch (e) {
    console.log(`no screenshot of ${name}: ${e.message}`);
  }
}

const app = spawn(program, {
  env: { ...process.env, RUSTATSU_DATA_DIR: path.join(temp, 'data'), RUSTATSU_TEST_SCRIPT: script, RUST_LOG: 'info,rustatsu_app=debug,html5ever=error', NO_COLOR: '1' },
  stdio: ['ignore', 'pipe', 'pipe'],
});
const problems = [];
const outcome = await new Promise((done) => {
  setTimeout(() => done('took too long'), TIME_LIMIT);
  app.on('error', (e) => done(`did not start: ${e.message}`));
  app.on('exit', (code, signal) => done(`the app ended by itself (${signal || code})`));
  const read = (stream) => {
    let rest = '';
    stream.setEncoding('utf8').on('data', (text) => {
      const lines = (rest + text).split(/\r?\n/);
      rest = lines.pop();
      for (const line of lines) {
        console.log(line);
        const [, word, detail] = /SMOKE (\w+) ?(.*)/.exec(line) || [];
        if (word === 'shot') screenshot(detail);
        else if (word === 'passed') done(null);
        else if (word === 'failed') {
          screenshot('failed');
          done(detail);
        } else if (/ERROR/.test(line)) problems.push(line);
      }
    });
  };
  read(app.stdout);
  read(app.stderr);
});
app.removeAllListeners('exit');
if (windows) try { execFileSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' }); } catch { /* Gone already. */ }
else app.kill();
site.close();

const failures = [
  outcome,
  !outcome && answers?.image !== 'refused' && `a website could load a picture through the app: ${JSON.stringify(answers)}`,
  !outcome && answers?.command !== 'refused' && `a website could use a command of the app: ${JSON.stringify(answers)}`,
  ...problems.map((line) => `an error in the log: ${line}`),
].filter(Boolean);
await new Promise((done) => setTimeout(done, 1000));
try { fs.rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 }); } catch { /* A browser process may still hold its profile. */ }
console.log(failures.length ? `\nFAILED\n${failures.join('\n')}` : '\nThe app works here.');
process.exit(failures.length ? 1 : 0);
