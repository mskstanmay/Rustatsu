// One page image of the reader.

import { button, h, img, prefs } from '../core.js';
import { emptyBorders, isLong } from './logic.js';

export const pageUrl = (r, p) => img(r.manga.source, p.url);

/** Page image with a placeholder and a retry button. `load()` starts it. */
export function pageBox(r, p, i, onsize) {
  const box = h('div', { class: 'page pending', 'data-page': i, 'data-label': `Page ${i + 1}` });
  let attempt = 0;
  box.load = () => {
    if (box.started) return;
    box.started = true;
    box.classList.add('pending');
    box.classList.remove('failed');
    const crop = r.mode !== 'webtoon' && prefs.get('crop') && !box.uncropped;
    // Looking at the pixels is only allowed when the image was asked for this way.
    const image = h('img', { alt: `Page ${i + 1}`, draggable: 'false', crossorigin: crop ? 'anonymous' : null });
    image.addEventListener('load', () => {
      if (crop && !image.dataset.cropped) cropBorders(image);
      box.classList.remove('pending');
      // Fitting a long strip into the window would make it an unreadable sliver.
      box.classList.toggle('long', isLong(image.naturalWidth, image.naturalHeight));
      onsize?.(box);
    });
    image.addEventListener('error', () => {
      box.started = false;
      // Should a webview refuse to ask this way, the page is still worth showing with its borders.
      if (crop && !box.uncropped) {
        box.uncropped = true;
        box.load();
        return;
      }
      box.classList.remove('pending');
      box.classList.add('failed');
      box.replaceChildren(h('p', { text: `Page ${i + 1} did not load.` }), button('Try again', (e) => { e.stopPropagation(); attempt += 1; box.load(); }));
      onsize?.(box);
    });
    const url = pageUrl(r, p);
    // A new query string makes the webview ask again instead of reusing the failure.
    image.src = attempt && !url.startsWith('data:') ? `${url}?retry=${attempt}` : url;
    box.replaceChildren(image);
  };
  return box;
}

function cropBorders(image) {
  const scale = Math.min(1, 500 / image.naturalWidth);
  const [width, height] = [Math.round(image.naturalWidth * scale), Math.round(image.naturalHeight * scale)];
  if (width < 50 || height < 50) return;
  const canvas = Object.assign(document.createElement('canvas'), { width, height });
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(image, 0, 0, width, height);
  let data;
  try {
    ({ data } = context.getImageData(0, 0, width, height));
  } catch {
    return;
  }
  const sides = emptyBorders(data, width, height);
  if (!sides) return;
  if (CSS.supports('object-view-box', 'inset(1%)')) {
    image.style.objectViewBox = `inset(${sides.map((x) => `${(x * 100).toFixed(2)}%`).join(' ')})`;
    return;
  }
  // WebKit (Linux and macOS) cannot show a part of an image, so it gets a picture of that part.
  const [top, right, bottom, left] = sides;
  const [w, h2] = [image.naturalWidth, image.naturalHeight];
  canvas.width = Math.round(w * (1 - left - right));
  canvas.height = Math.round(h2 * (1 - top - bottom));
  context.drawImage(image, -Math.round(w * left), -Math.round(h2 * top));
  image.dataset.cropped = '1';
  image.src = canvas.toDataURL('image/jpeg', 0.92);
}
