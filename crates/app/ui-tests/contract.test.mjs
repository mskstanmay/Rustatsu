// What no single file can show: that the modules, the commands and the colours fit together.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { PAPERS } from '../ui/js/reader/logic.js';

const app = join(dirname(fileURLToPath(import.meta.url)), '..');
const ui = join(app, 'ui');
const read = (...path) => readFileSync(join(...path), 'utf8');
const files = readdirSync(join(ui, 'js'), { recursive: true }).filter((f) => f.endsWith('.js')).map((f) => join(ui, 'js', f));
const source = new Map(files.map((f) => [f, read(f)]));
const css = read(ui, 'style.css');

function exportsOf(file) {
  const text = source.get(file);
  const names = [...text.matchAll(/^export (?:async )?(?:function|const|let|class) (\w+)/gm)].map((m) => m[1]);
  for (const [, from] of text.matchAll(/^export \* from '(.+?)'/gm)) names.push(...exportsOf(join(dirname(file), from)));
  return names;
}

test('imports exist and are used', () => {
  for (const [file, text] of source) {
    const where = relative(ui, file);
    for (const [, list, from] of text.matchAll(/^import \{([^}]*)\} from '(.+?)'/gm)) {
      const target = join(dirname(file), from);
      assert.ok(source.has(target), `${where}: no module ${from}`);
      const offered = exportsOf(target);
      for (const item of list.split(',').map((s) => s.trim()).filter(Boolean)) {
        const [name, local = name] = item.split(' as ');
        assert.ok(offered.includes(name), `${where}: ${from} has no ${name}`);
        assert.ok(text.match(new RegExp(`\\b${local}\\b`, 'g')).length > 1, `${where}: ${local} is never used`);
      }
    }
  }
});

test('the page and Rust know the same commands', () => {
  const handler = read(app, 'src/main.rs').match(/generate_handler!\[([^\]]*)\]/)[1];
  const offered = new Set([...handler.matchAll(/\w+::(\w+)/g)].map((m) => m[1]));
  const all = [...source.values(), read(ui, 'boot.js')].join('\n');
  const used = new Set([...all.matchAll(/invoke\(\s*'(\w+)'/g)].map((m) => m[1]));
  assert.ok(used.size > 50, 'the pattern still finds commands');
  assert.deepEqual([...used].filter((c) => !offered.has(c)), [], 'called, but not in main.rs');
  assert.deepEqual([...offered].filter((c) => !used.has(c)), [], 'in main.rs, but never called');
});

test('remote text is never read as HTML', () => {
  for (const [file, text] of source) assert.doesNotMatch(text, /\.(innerHTML|outerHTML)\b|insertAdjacentHTML|document\.write/, relative(ui, file));
});

// ---------- contrast (WCAG 2) ----------

function luminance(hex) {
  const long = hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join('') : hex.slice(1);
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(long.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

test('reader text is readable on every background', () => {
  for (const [name, { paper, text, muted }] of Object.entries(PAPERS)) {
    for (const colour of [text, muted]) assert.ok(contrast(colour, paper) >= 4.5, `${name}: ${colour} on ${paper} is ${contrast(colour, paper).toFixed(2)}`);
  }
});

test('theme colours are readable', () => {
  const colours = (selector) => {
    const block = css.slice(css.indexOf(`\n${selector} {`)).match(/\{([^}]*)\}/)[1];
    return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*(#[0-9a-f]{3,6}|var\(--kachi\))/g)].map(([, k, v]) => [k, v.startsWith('#') ? v : '#18272f']));
  };
  const dark = colours(':root');
  const themes = { dark, light: { ...dark, ...colours(':root[data-theme=light]') }, black: { ...dark, ...colours(':root[data-theme=black]') } };
  const pairs = [['text', 'bg'], ['muted', 'bg'], ['muted', 'rail'], ['muted', 'raised'], ['link', 'bg'], ['link', 'raised'], ['on-accent', 'accent'], ['danger', 'danger-bg'], ['accent', 'rail']];
  for (const [name, theme] of Object.entries(themes)) {
    for (const [a, b] of pairs) assert.ok(contrast(theme[a], theme[b]) >= 4.5, `${name}: ${a} on ${b} is ${contrast(theme[a], theme[b]).toFixed(2)}`);
  }
});
