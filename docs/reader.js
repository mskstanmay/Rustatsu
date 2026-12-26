// The small reader on the project page, and the copy buttons. Without this script the page
// shows one spread of the book and plain code blocks.

const PAGES = [
  'yellow title page with large calligraphy', 'a crowd bowing before the peak of Mount Fuji',
  'people in patterned robes bowing beside pine trees', 'a long-haired ascetic with a staff, sitting on a rock',
  'the end of his robe, his prayer beads and a pair of wooden sandals', 'the snow-covered peak above low hills',
  'the long slope of the mountain under a clouded sky', 'travellers with large hats in front of the mountain',
  'three travellers looking up at the mountain', 'cranes standing at the water, the mountain far behind',
  'wooded hills with the mountain behind them', 'a New Year crowd below the peak',
  'a fish-shaped roof ornament, the mountain behind it', 'geese resting among grasses',
  'two geese flying over the mountain’s reflection',
];

const viewer = document.querySelector('.viewer');
const stage = viewer.querySelector('.stage');
const sheet = viewer.querySelector('.sheet');
const slider = viewer.querySelector('input');
const counter = viewer.querySelector('.counter');
const [left, right] = viewer.querySelectorAll('.turn');
const narrow = matchMedia('(max-width: 820px)');

let mode = 'rtl';
let at = 1; // Index of the first page shown.

const src = (i) => `img/fuji-${String(i + 1).padStart(2, '0')}.webp`;

function image(i) {
  const img = new Image(860, 1384);
  if (mode === 'strip') img.loading = 'lazy'; // Must come before `src`.
  img.src = src(i);
  img.alt = `Page ${i + 1}: ${PAGES[i]}`;
  return img;
}

/** The title page stands alone, then pages come in pairs. Narrow screens show one at a time. */
function spreadOf(i) {
  if (narrow.matches || i === 0) return [i];
  const first = i % 2 ? i : i - 1;
  return [first, first + 1].filter((p) => p < PAGES.length);
}

function label() {
  const shown = mode === 'strip' ? [at] : spreadOf(at);
  const name = shown.map((p) => p + 1).join('–');
  counter.textContent = `${name} / ${PAGES.length}`;
  slider.value = at + 1;
  slider.setAttribute('aria-valuetext', `Page ${name} of ${PAGES.length}`);
  const [isFirst, isLast] = [shown[0] === 0, shown.at(-1) === PAGES.length - 1];
  const nextIsLeft = mode === 'rtl';
  left.disabled = nextIsLeft ? isLast : isFirst;
  right.disabled = nextIsLeft ? isFirst : isLast;
  left.setAttribute('aria-label', nextIsLeft ? 'Next page' : 'Previous page');
  right.setAttribute('aria-label', nextIsLeft ? 'Previous page' : 'Next page');
}

function show(i) {
  at = Math.min(Math.max(i, 0), PAGES.length - 1);
  if (mode === 'strip') {
    // Not scrollIntoView: that would also move the whole page.
    stage.scrollTop = sheet.children[at].offsetTop - sheet.offsetTop;
  } else {
    const spread = spreadOf(at);
    at = spread[0];
    const images = spread.map(image);
    sheet.replaceChildren(...(mode === 'rtl' ? images.reverse() : images));
    // The next spread is ready before the page is turned.
    for (const p of spreadOf(Math.min(spread.at(-1) + 1, PAGES.length - 1))) new Image().src = src(p);
  }
  label();
}

/** `step` is 1 for forward and -1 for back, whatever the direction. */
function turn(step) {
  if (mode === 'strip') return show(at + step);
  const spread = spreadOf(at);
  const next = step > 0 ? spread.at(-1) + 1 : spread[0] - 1;
  if (next >= 0 && next < PAGES.length) show(next);
}
/** The side of the screen that was pressed: -1 left, 1 right. */
const press = (side) => turn(mode === 'rtl' ? -side : side);

function setMode(next) {
  mode = next;
  viewer.dataset.mode = mode;
  slider.dir = mode === 'rtl' ? 'rtl' : 'ltr';
  for (const b of viewer.querySelectorAll('[data-set]')) b.setAttribute('aria-pressed', String(b.dataset.set === mode));
  if (mode === 'strip') sheet.replaceChildren(...PAGES.map((_, i) => image(i)));
  else stage.scrollTop = 0;
  show(at);
}

viewer.addEventListener('click', (e) => {
  const button = e.target.closest('button');
  if (button?.dataset.set) return setMode(button.dataset.set);
  if (button?.dataset.turn) return press(button.dataset.turn === 'left' ? -1 : 1);
  if (mode !== 'strip' && stage.contains(e.target)) {
    const box = stage.getBoundingClientRect();
    press(e.clientX < box.left + box.width / 2 ? -1 : 1);
  }
});
stage.addEventListener('keydown', (e) => {
  const side = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
  if (!side || e.altKey || e.ctrlKey || e.metaKey) return;
  e.preventDefault();
  press(side);
});
slider.addEventListener('input', () => show(slider.value - 1));
stage.addEventListener('scroll', () => {
  if (mode !== 'strip') return;
  const middle = stage.scrollTop + stage.clientHeight / 2;
  const i = [...sheet.children].findLastIndex((img) => img.offsetTop - sheet.offsetTop <= middle);
  if (i >= 0 && i !== at) { at = i; label(); }
}, { passive: true });
narrow.addEventListener('change', () => show(at));

for (const el of viewer.querySelectorAll('[hidden]')) el.hidden = false;
slider.dir = 'rtl';
label();
if (narrow.matches) show(at);

for (const block of document.querySelectorAll('.code')) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'copy';
  button.textContent = 'Copy';
  button.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(block.querySelector('code').textContent);
      button.textContent = 'Copied';
    } catch {
      button.textContent = 'Not copied';
    }
    setTimeout(() => { button.textContent = 'Copy'; }, 2000);
  });
  block.append(button);
}
