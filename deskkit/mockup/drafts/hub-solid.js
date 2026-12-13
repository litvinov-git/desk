// Not ported: A3 made heavier and more solid, after Tidal's dark theme: pure black, bold headings, filled blocks instead
// of hairlines. The same layout in three fonts, and once with square corners (the desktop's rule today).
// The fonts in fonts-try/ are OFL, fetched from google/fonts to compare.
{
const [W, H] = (Q.get('size') ?? '1920x1080').split('x').map(Number);
document.head.insertAdjacentHTML('beforeend', '<style>' + [['Figtree', 'Figtree'], ['Mulish', 'Mulish'], ['Hanken', 'Hanken']]
  .map(([n, f]) => `@font-face{font-family:try-${n};src:url(fonts-try/${f}.ttf);font-weight:100 900}`).join('') + '</style>');
const abs = (x, y, w, h, css = '') => `position:absolute;left:${x}px;top:${y}px;width:${w}px;height:${h}px;${css}`;
const box = (x, y, w, h, css, inner = '') => `<div style="${abs(x, y, w, h, css)}">${inner}</div>`;
const R = 'text-align:right;', C = 'text-align:center;', NUM = 'font-variant-numeric:tabular-nums;';
const TEXT = '#ffffff', MID = '#a5a5ac', CARD = '#161618', LIT = '#26262a', TRACK = '#303035';
const ic = '/usr/share/icons/hicolor/';
const APPS = [['Firefox', ic + '256x256/apps/firefox.png'], ['Files', ic + 'scalable/apps/org.gnome.Nautilus.svg'],
  ['Terminal', ic + 'scalable/apps/rio.svg'], ['Telegram', ic + '256x256/apps/org.telegram.desktop.png'],
  ['Discord', ic + '256x256/apps/discord.png'], ['Emacs', ic + 'scalable/apps/emacs.svg'], ['GIMP', ic + '256x256/apps/gimp.png'],
  ['mpv', ic + '128x128/apps/mpv.png'], ['btop++', ic + 'scalable/apps/btop.svg'], ['Bluetooth', ic + '256x256/status/blueman.png']];
const PATHS = {
  wifi: 'M1.5 6a9.5 9.5 0 0 1 13 0M4 8.8a6 6 0 0 1 8 0M6.6 11.5a2.5 2.5 0 0 1 2.8 0',
  bt: 'M4.5 5l7 6-3.5 3V2l3.5 3-7 6', vol: 'M2 6h3l3.5-3v10L5 10H2zM11 5.5a4 4 0 0 1 0 5',
  sun: 'M8 5.2a2.8 2.8 0 1 0 0 5.6a2.8 2.8 0 1 0 0-5.6M8 1v1.8M8 13.2V15M1 8h1.8M13.2 8H15M3 3l1.3 1.3M11.7 11.7L13 13M3 13l1.3-1.3M11.7 4.3L13 3',
  bat: 'M1.5 5h11v6h-11zM14.5 7v2M3.5 7h6v2h-6z',
};
const wave = i => Math.min(1, Math.max(0.03, 0.14 + 0.1 * Math.sin(i / 3) + 0.08 * Math.sin(i / 1.3) + (i > 38 && i < 46 ? 0.45 : 0)));
const net = i => (i > 20 && i < 34 ? 0.8 : 0.06) + 0.1 * Math.abs(Math.sin(i));
const spark = (x, y, w, h, f) => {
  const p = Array.from({ length: 60 }, (_, i) => `${(i * w / 59).toFixed(1)},${(h - 2 - f(i) * (h - 4)).toFixed(1)}`).join(' ');
  return `<svg style="${abs(x, y, w, h)}" width="${w}" height="${h}"><polygon points="0,${h} ${p} ${w},${h}" fill="#ffffff20"/><polyline points="${p}" fill="none" stroke="#fff" stroke-width="2"/></svg>`;
};
const CORES = [34, 8, 61, 5, 12, 22, 3, 100];
const PROCS = [['firefox', '8.2%', '1.4 GB'], ['rio', '3.1%', '212 MB'], ['compositor', '1.7%', '96 MB'], ['Isolated Web Co', '1.2%', '640 MB']];

for (const [id, title, font, r, boxes = true, lighter = 0] of [['look-a4-figtree', 'A4: Figtree', 'Figtree', 8], ['look-a4-mulish', 'A4: Mulish', 'Mulish', 8],
  ['look-a4-hanken', 'A4: Hanken Grotesk', 'Hanken', 8], ['look-a4-square', 'A4: square', 'Figtree', 0]]) {
  // Text centred on `y`.
  const tx = (x, y, w, size, color, s, weight = 600, css = '') => box(x, y - size, w, size * 2,
    `font-family:try-${font};font-weight:${weight - lighter};font-size:${size}px;line-height:${size * 2}px;color:${color};white-space:nowrap;overflow:hidden;text-overflow:ellipsis;${css}`, s);
  const card = (x, y, w, h, fill = CARD) => !boxes && fill === CARD ? '' : box(x, y, w, h, `background:${fill};border-radius:${r}px`);
  const bar = (x, y, w, f) => box(x, y, w, 10, `background:${TRACK};border-radius:${r / 2}px`) + box(x, y, Math.max(4, w * f), 10, `background:${TEXT};border-radius:${r / 2}px`);
  const icon = (n, x, y) => `<svg style="${abs(x, y - 11, 22, 22)}" width="22" height="22" viewBox="0 0 16 16" fill="none" stroke="#fff" stroke-width="1.6"><path d="${PATHS[n]}"/></svg>`;
  const lw = 560, gap = 64, cols = 7, cell = 160, x0 = Math.round((W - lw - gap - cols * cell) / 2), P = boxes ? 18 : 0;
  let s = tx(x0 - 5, 82, lw, 104, TEXT, '14:07', 800, 'letter-spacing:-3px;') + tx(x0, 159, lw, 22, MID, 'Saturday, 12 December', 600);
  let y = 194;
  const half = (lw - 8) / 2;
  const tile = (x, yy, w, i, name, value, note = '') => { s += card(x, yy, w, 64) + icon(i, x + P, yy + 32) + tx(x + P + 36, yy + 22, w - P - 44, 17, TEXT, value, 700, NUM) + tx(x + P + 36, yy + 43, w - P - 44, 13, MID, name + (note && ' · ' + note), 600, NUM); };
  tile(x0, y, half, 'wifi', 'Wi-Fi', 'Homelab 5G', '−52 dBm · 5 GHz'); tile(x0 + half + 8, y, half, 'bt', 'Bluetooth', 'WH-1000XM4', '80%'); y += 72;
  tile(x0, y, half, 'vol', 'Volume', '74%', 'mic off'); tile(x0 + half + 8, y, half, 'sun', 'Brightness', '60%'); y += 72;
  tile(x0, y, lw, 'bat', 'Battery', '82%', '4 h 10 m · 7.2 W'); s += bar(x0 + lw - P - 250, y + 27, 250, 0.82); y += 64;
  const head = (name, note) => { y += 38; s += tx(x0, y, lw, 22, TEXT, name, 800) + tx(x0, y + 2, lw, 14, MID, note, 600, R + NUM); y += 24; };
  head('Storage', '↓ 1.2 MB/s   ↑ 84 KB/s');
  s += card(x0, y, lw, 124);
  [['Memory', '5.1 / 15.5 GB', 0.33], ['Swap', '164 MB / 8 GB', 0.02], ['/', '290 / 476 GB', 0.61], ['/home', '750 / 916 GB', 0.82]].forEach(([n, v, f], i) => {
    const g = boxes ? P : 40, w = (lw - 2 * P - g) / 2, x = x0 + P + (i % 2) * (w + g), yy = y + 28 + Math.floor(i / 2) * 54;
    s += tx(x, yy, w, 15, TEXT, n, 700) + tx(x, yy, w, 14, MID, v, 600, R + NUM) + bar(x, yy + 15, w, f);
  });
  y += 124;
  head('Processor', '3.20 GHz · 54° · load 0.42');
  s += card(x0, y, lw, 180) + tx(x0 + P, y + 34, 100, 32, TEXT, '12%', 800, NUM) + spark(x0 + P + 92, y + 12, lw - 2 * P - 92, 44, wave);
  const cw = (lw - 2 * P - 7 * 8) / 8;
  CORES.forEach((v, i) => { const x = x0 + P + i * (cw + 8), bh = Math.max(5, Math.round(46 * v / 100));
    s += box(x, y + 66, cw, 46, `background:${TRACK};border-radius:${r / 2}px`) + box(x, y + 112 - bh, cw, bh, `background:${TEXT};border-radius:${r / 2}px`) + tx(x, y + 122, cw, 12, MID, v + '%', 600, C + NUM); });
  s += tx(x0 + P, y + 153, 90, 15, TEXT, 'Network', 700) + spark(x0 + P + 92, y + 139, 190, 28, net) + tx(x0 + P, y + 153, lw - 2 * P, 15, TEXT, '↓ 2.4 MB/s   ↑ 38 KB/s', 700, R + NUM);
  y += 180;
  head('Processes', '412 tasks · up 3 d 4 h');
  s += card(x0, y, lw, 124);
  PROCS.forEach(([n, c, m], i) => { const yy = y + 20 + i * 28; s += tx(x0 + P, yy, 300, 15, TEXT, n, 700) + tx(x0, yy, lw - P - 100, 14, MID, c, 600, R + NUM) + tx(x0, yy, lw - P, 14, MID, m, 600, R + NUM); });
  const gx = x0 + lw + gap, gw = cols * cell;
  s += card(gx + 6, 40, gw - 12, 56) + `<svg style="${abs(gx + 28, 58, 20, 20)}" width="20" height="20" viewBox="0 0 16 16" fill="none" stroke="#fff" stroke-width="2"><circle cx="7" cy="7" r="5"/><path d="M11 11l4 4"/></svg>`;
  if (!boxes) s += box(gx + 28, 94, gw - 56, 2, `background:${TRACK}`);
  for (let i = 0; i < cols * 5; i++) {
    const [n, src] = APPS[i % APPS.length], cx = gx + (i % cols) * cell, cy = 112 + Math.floor(i / cols) * 188;
    s += (i === 0 ? card(cx + 6, cy, cell - 12, 176, LIT) : '') + `<img src="file://${src}" style="${abs(cx + 32, cy + 22, 96, 96, 'object-fit:contain')}">` + tx(cx + 8, cy + 148, cell - 16, 16, TEXT, n, 700, C);
  }
  draft({ id, title, w: W, h: H, html: box(-8, -8, W, H, 'background:#000', s) });
}
}
