// Not ported: three directions for the hub's look, with the same information, to choose from. A: no boxes, type and
// alignment only. B: one card grid for everything. C: a modern shell (round corners, an accent, rings and sliders).
// Drawn for 1920x1080 and up; the icons are this machine's, where installed.
{
const [W, H] = (Q.get('size') ?? '1920x1080').split('x').map(Number);
const abs = (x, y, w, h, css = '') => `position:absolute;left:${x}px;top:${y}px;width:${w}px;height:${h}px;${css}`;
const box = (x, y, w, h, css, inner = '') => `<div style="${abs(x, y, w, h, css)}">${inner}</div>`;
const tx = (x, y, w, size, color, s, css = '') => box(x, y - size, w, size * 2,
  `font-size:${size}px;line-height:${size * 2}px;color:${color};white-space:nowrap;overflow:hidden;text-overflow:ellipsis;${css}`, s);
const R = 'text-align:right;', C = 'text-align:center;', NUM = 'font-variant-numeric:tabular-nums;';
const FG = 'var(--text)', DIM = 'var(--secondary)', HI = 'var(--accent_hover)', LINE = 'var(--outline)';
const ic = '/usr/share/icons/hicolor/';
const APPS = [['Firefox', ic + '256x256/apps/firefox.png'], ['Files', ic + 'scalable/apps/org.gnome.Nautilus.svg'],
  ['Terminal', ic + 'scalable/apps/rio.svg'], ['Telegram', ic + '256x256/apps/org.telegram.desktop.png'],
  ['Discord', ic + '256x256/apps/discord.png'], ['Emacs', ic + 'scalable/apps/emacs.svg'], ['GIMP', ic + '256x256/apps/gimp.png'],
  ['mpv', ic + '128x128/apps/mpv.png'], ['btop++', ic + 'scalable/apps/btop.svg'], ['Bluetooth', ic + '256x256/status/blueman.png']];
const app = i => APPS[i % APPS.length];
const img = (src, x, y, s) => `<img src="file://${src}" style="${abs(x, y, s, s, 'object-fit:contain')}">`;
const wave = (i) => Math.min(1, Math.max(0.03, 0.14 + 0.1 * Math.sin(i / 3) + 0.08 * Math.sin(i / 1.3) + (i > 38 && i < 46 ? 0.45 : 0)));
const spark = (x, y, w, h, color, f = wave, fill = 'none') => {
  const p = Array.from({ length: 60 }, (_, i) => `${(i * w / 59).toFixed(1)},${(h - 1 - f(i) * (h - 2)).toFixed(1)}`).join(' ');
  return `<svg style="${abs(x, y, w, h)}" width="${w}" height="${h}">` + (fill === 'none' ? '' : `<polygon points="0,${h} ${p} ${w},${h}" fill="${fill}"/>`) +
    `<polyline points="${p}" fill="none" stroke="${color}" stroke-width="1.5"/></svg>`;
};
const net = i => (i > 20 && i < 34 ? 0.8 : 0.06) + 0.1 * Math.abs(Math.sin(i));
const netUp = i => 0.05 + 0.3 * Math.abs(Math.sin(i / 5));
const CORES = [34, 8, 61, 5, 12, 22, 3, 100];
const PROCS = [['firefox', '8.2%', '1.4 GB'], ['rio', '3.1%', '212 MB'], ['compositor', '1.7%', '96 MB'], ['Isolated Web Co', '1.2%', '640 MB'],
  ['mpd', '0.6%', '38 MB'], ['Telegram', '0.4%', '410 MB'], ['mpdgrid', '0.3%', '122 MB'], ['hub', '0.2%', '71 MB']];
const coreBars = (x, y, w, h, color, track, r = 0) => CORES.map((v, i) => {
  const cw = (w - 7 * 8) / 8, cx = x + i * (cw + 8), bh = Math.max(2, Math.round(h * v / 100));
  return box(cx, y, cw, h, `background:${track};border-radius:${r}px`) + box(cx, y + h - bh, cw, bh, `background:${color};border-radius:${r}px`) +
    tx(cx - 4, y + h + 11, cw + 8, 11, DIM, v + '%', C + NUM) + tx(cx, y + h + 27, cw, 11, DIM, i, C + 'opacity:.6;');
}).join('');
const mag = (x, y, color) => `<svg style="${abs(x, y, 16, 16)}" width="16" height="16" fill="none" stroke="${color}" stroke-width="1.5"><circle cx="7" cy="7" r="5"/><line x1="11" y1="11" x2="15" y2="15"/></svg>`;
const page = (id, title, html, bg = 'var(--window)') => draft({ id, title, w: W, h: H, html: box(-8, -8, W, H, `background:${bg}`, html) });

// A: quiet. A narrow left column of aligned label and value rows; names only under the icons.
{
  const cw = 420, gap = 120, cols = 6, cell = 150, total = cw + gap + cols * cell, x0 = Math.round((W - total) / 2), top = Math.round((H - 880) / 2);
  let s = tx(x0 - 6, top + 70, cw, 120, HI, '14:07', 'font-weight:200;letter-spacing:-2px;') + tx(x0, top + 160, cw, 18, DIM, 'Saturday, 12 December');
  let y = top + 220;
  const row = (label, value, note = '') => { s += tx(x0, y, 110, 14, DIM, label) + tx(x0 + 110, y, cw - 110, 14, FG, value, NUM) + tx(x0 + 110, y, cw - 110, 13, DIM, note, R + NUM); y += 30; };
  row('Wi-Fi', 'Homelab 5G', '−52 dBm · 5.2 GHz'); row('Bluetooth', 'WH-1000XM4', '80%'); row('Volume', '74%', 'mic off'); row('Brightness', '60%'); row('Battery', '82%', '4 h 10 m · 7.2 W');
  y += 24;
  const meter = (label, value, f) => { s += tx(x0, y, 110, 14, DIM, label) + tx(x0 + 110, y, cw - 110, 13, FG, value, R + NUM) + box(x0 + 110, y - 1, 150, 2, `background:${LINE}`) + box(x0 + 110, y - 1, 150 * f, 2, `background:${FG}`); y += 30; };
  meter('Memory', '5.1 / 15.5 GB', 0.33); meter('Swap', '164 MB / 8 GB', 0.02); meter('/', '290 / 476 GB', 0.61); meter('/home', '750 / 916 GB', 0.82);
  row('Disk I/O', '↓ 1.2 MB/s   ↑ 84 KB/s');
  y += 24;
  s += tx(x0, y, 110, 14, DIM, 'CPU') + tx(x0 + 110, y, 80, 20, HI, '12%', NUM) + tx(x0 + 110, y, cw - 110, 13, DIM, '3.20 GHz · 54° · load 0.42', R + NUM);
  s += spark(x0 + 110, y + 18, cw - 110, 40, DIM) + coreBars(x0 + 110, y + 70, cw - 110, 24, FG, LINE); y += 160;
  s += tx(x0, y, 110, 14, DIM, 'Network') + spark(x0 + 110, y - 14, 150, 28, DIM, net) + tx(x0 + 110, y, cw - 110, 13, FG, '↓ 2.4 MB/s   ↑ 38 KB/s', R + NUM); y += 44;
  s += tx(x0, y, 110, 14, DIM, 'Processes') + tx(x0 + 110, y, cw - 110, 13, DIM, '412 tasks · up 3 d 4 h', R + NUM); y += 26;
  for (const [n, c, m] of PROCS.slice(0, 4)) { s += tx(x0 + 110, y, 160, 13, FG, n) + tx(x0 + 110, y, 220, 13, DIM, c, R + NUM) + tx(x0 + 110, y, cw - 110, 13, DIM, m, R + NUM); y += 22; }
  const gx = x0 + cw + gap;
  s += mag(gx + 39, top + 20, DIM) + box(gx + 39, top + 46, cols * cell - 78, 1, `background:${LINE}`);
  for (let i = 0; i < cols * 5; i++) {
    const [n, src] = app(i), cx = gx + (i % cols) * cell, cy = top + 90 + Math.floor(i / cols) * 156;
    s += img(src, cx + 39, cy + 10, 72) + tx(cx, cy + 106, cell, 14, i === 0 ? HI : FG, n, C) + (i === 0 ? box(cx + 55, cy + 124, 40, 2, `background:${HI}`) : '');
  }
  page('look-a-quiet', 'A: quiet', s);
}

// B: cards on one grid. Every block is a card with the same padding, gap and label place; the apps sit in one too.
{
  const g = 12, m = 24, left = 640, P = 20;
  let s = '';
  const card = (x, y, w, h, label, inner, value = '') => { s += box(x, y, w, h, 'background:var(--panel)') + (label ? tx(x + P, y + 24, w - 2 * P, 13, DIM, label) : '') + tx(x + P, y + 24, w - 2 * P, 13, DIM, value, R + NUM) + inner; };
  const half = (left - g) / 2, third = (left - 2 * g) / 3;
  let y = m;
  card(m, y, left, 176, '', tx(m + P, y + 80, left, 104, HI, '14:07', 'font-weight:300;') + tx(m + P + 4, y + 148, left, 17, DIM, 'Saturday, 12 December')); y += 176 + g;
  const stat = (x, w, label, big, note, f) => card(x, y, w, 108, label, tx(x + P, y + 60, w - 2 * P, 24, HI, big) + tx(x + P, y + 88, w - 2 * P, 13, DIM, note, NUM) + (f === null ? '' : box(x, y + 105, w, 3, `background:${LINE}`) + box(x, y + 105, w * f, 3, `background:${FG}`)));
  stat(m, half, 'Wi-Fi', 'Homelab 5G', '−52 dBm · 5.2 GHz', null); stat(m + half + g, half, 'Bluetooth', 'WH-1000XM4', '80% battery', null); y += 108 + g;
  stat(m, third, 'Volume', '74%', 'mic off', 0.74); stat(m + third + g, third, 'Brightness', '60%', 'screen', 0.6); stat(m + 2 * (third + g), third, 'Battery', '82%', '4 h 10 m · 7.2 W', 0.82); y += 108 + g;
  card(m, y, left, 200, 'Processor', tx(m + P, y + 62, 120, 32, HI, '12%', NUM) + spark(m + P + 100, y + 42, left - 2 * P - 100, 48, FG, wave, 'var(--surface)') + coreBars(m + P, y + 108, left - 2 * P, 44, FG, 'var(--surface)'), '3.20 GHz · 54°C · load 0.42'); y += 200 + g;
  const meter = (x, w, yy, label, value, f) => tx(x + P, yy, w, 14, FG, label) + tx(x + P, yy, w - 2 * P, 13, DIM, value, R + NUM) + box(x + P, yy + 14, w - 2 * P, 4, 'background:var(--surface)') + box(x + P, yy + 14, (w - 2 * P) * f, 4, `background:${FG}`);
  card(m, y, half, 136, 'Memory', meter(m, half, y + 58, 'ram', '5.1 / 15.5 GB', 0.33) + meter(m, half, y + 100, 'swap', '164 MB / 8 GB', 0.02));
  card(m + half + g, y, half, 136, 'Disks', meter(m + half + g, half, y + 58, '/', '290 / 476 GB', 0.61) + meter(m + half + g, half, y + 100, '/home', '750 / 916 GB', 0.82), '↓ 1.2 MB/s  ↑ 84 KB/s'); y += 136 + g;
  const rest = H - m - y;
  card(m, y, half, rest, 'Network', tx(m + P, y + 56, half, 18, HI, '↓ 2.4 MB/s', NUM) + spark(m + P, y + 72, half - 2 * P, 36, FG, net, 'var(--surface)') + tx(m + P, y + 132, half, 18, HI, '↑ 38 KB/s', NUM) + spark(m + P, y + 148, half - 2 * P, 36, FG, netUp, 'var(--surface)'));
  card(m + half + g, y, half, rest, 'Processes', PROCS.slice(0, Math.floor((rest - 52) / 22)).map(([n, c, mm], i) => { const x = m + half + g + P, yy = y + 52 + i * 22, w = half - 2 * P; return tx(x, yy, w - 130, 13, FG, n) + tx(x, yy, w - 72, 13, DIM, c, R + NUM) + tx(x, yy, w, 13, DIM, mm, R + NUM); }).join(''), '412 · up 3 d 4 h');
  const rx = m + left + g, rw = W - rx - m;
  s += box(rx, m, rw, H - 2 * m, 'background:var(--panel)') + mag(rx + 24, m + 22, DIM) + box(rx, m + 60, rw, 2, `background:var(--window)`);
  const cols = Math.floor((rw - 32) / 168), cell = (rw - 32) / cols;
  for (let i = 0; i < cols * Math.floor((H - 2 * m - 90) / 164); i++) {
    const [n, src] = app(i), cx = rx + 16 + (i % cols) * cell, cy = m + 78 + Math.floor(i / cols) * 164;
    s += (i === 0 ? box(cx + 6, cy + 4, cell - 12, 152, 'background:var(--surface_hover)') : '') + img(src, cx + cell / 2 - 40, cy + 26, 80) + tx(cx + 10, cy + 132, cell - 20, 14, FG, n, C);
  }
  page('look-b-cards', 'B: cards', s);
}

// C: shell. A floating panel in the middle of the screen, round corners, one accent for what is on.
{
  const A = '#a8c7fa', ON = '#10213f', BG = '#16161a', CARD = '#202027', TRACK = '#33333c';
  const pw = Math.min(1640, W - 80), ph = Math.min(960, H - 80), px = (W - pw) / 2, py = (H - ph) / 2, g = 12, left = 600;
  let s = box(px, py, pw, ph, `background:${BG};border-radius:28px`);
  const card = (x, y, w, h, inner = '', css = `background:${CARD}`) => { s += box(x, y, w, h, css + ';border-radius:18px') + inner; };
  const x = px + 20; let y = py + 20;
  card(x, y, left, 120, tx(x + 24, y + 60, 300, 68, HI, '14:07', 'font-weight:600;') + tx(x + 260, y + 46, left - 284, 20, FG, 'Saturday', R) + tx(x + 260, y + 76, left - 284, 15, DIM, '12 December', R)); y += 120 + g;
  const half = (left - g) / 2;
  const toggle = (tx0, glyph, title, sub) => card(tx0, y, half, 68, box(tx0 + 14, y + 14, 40, 40, `background:${ON};border-radius:20px`) + tx(tx0 + 14, y + 34, 40, 17, A, glyph, C) + tx(tx0 + 66, y + 24, half - 80, 15, ON, title, 'font-weight:600;') + tx(tx0 + 66, y + 45, half - 80, 13, ON, sub), `background:${A}`);
  toggle(x, '≋', 'Homelab 5G', '−52 dBm · 5.2 GHz'); toggle(x + half + g, 'ᛒ', 'WH-1000XM4', '80% battery'); y += 68 + g;
  const slider = (glyph, label, f) => { card(x, y, left, 44, box(x, y, left * f, 44, `background:${TRACK};border-radius:18px`) + tx(x + 18, y + 22, 30, 16, A, glyph) + tx(x + 48, y + 22, 300, 14, FG, label) + tx(x, y + 22, left - 18, 14, FG, Math.round(f * 100) + '%', R + NUM)); y += 44 + 8; };
  slider('♪', 'Volume · mic off', 0.74); slider('☀', 'Brightness', 0.6); y += 4;
  const fifth = (left - 4 * 8) / 5;
  const ring = (i, f, label, note) => { const cx = x + i * (fifth + 8), r = 30, len = 2 * Math.PI * r;
    card(cx, y, fifth, 128, `<svg style="${abs(cx + fifth / 2 - 36, y + 12, 72, 72)}" width="72" height="72" fill="none" stroke-width="7"><circle cx="36" cy="36" r="${r}" stroke="${TRACK}"/><circle cx="36" cy="36" r="${r}" stroke="${A}" stroke-linecap="round" stroke-dasharray="${f * len} ${len}" transform="rotate(-90 36 36)"/></svg>` + tx(cx, y + 48, fifth, 15, HI, Math.round(f * 100) + '%', C + NUM) + tx(cx, y + 98, fifth, 13, FG, label, C) + tx(cx, y + 115, fifth, 11, DIM, note, C + NUM)); };
  ring(0, 0.82, 'Battery', '4 h 10 m · 7 W'); ring(1, 0.33, 'Memory', '5.1 / 15.5 GB'); ring(2, 0.02, 'Swap', '164 MB / 8 GB'); ring(3, 0.61, '/', '290 / 476 GB'); ring(4, 0.82, '/home', '750 / 916 GB'); y += 128 + g;
  card(x, y, left, 176, tx(x + 20, y + 28, 60, 14, DIM, 'CPU') + tx(x + 60, y + 28, 80, 22, HI, '12%', NUM) + tx(x, y + 28, left - 20, 13, DIM, '3.20 GHz · 54°C · load 0.42', R + NUM) + spark(x + 20, y + 48, left / 2 - 40, 108, A, wave, '#a8c7fa22') + coreBars(x + left / 2, y + 48, left / 2 - 20, 72, A, TRACK, 6)); y += 176 + g;
  const rest = py + ph - 20 - y;
  card(x, y, half, rest, tx(x + 20, y + 24, half, 14, DIM, 'Network') + tx(x, y + 24, half - 20, 11, DIM, '↓1.2 M ↑84 K disk', R + NUM) + tx(x + 20, y + 50, half, 15, HI, '↓ 2.4 MB/s', NUM) + spark(x + 20, y + 62, half - 40, Math.max(12, rest / 2 - 66), A, net) + tx(x + 20, y + rest / 2 + 16, half, 15, HI, '↑ 38 KB/s', NUM) + spark(x + 20, y + rest / 2 + 28, half - 40, Math.max(12, rest / 2 - 40), A, netUp));
  const qx = x + half + g;
  card(qx, y, half, rest, tx(qx + 20, y + 24, half, 14, DIM, 'Processes') + tx(qx, y + 24, half - 20, 12, DIM, '412 · up 3 d 4 h', R + NUM) + PROCS.slice(0, Math.floor((rest - 52) / 22)).map(([n, c, mm], i) => { const yy = y + 50 + i * 22; return tx(qx + 20, yy, half - 170, 13, FG, n) + tx(qx, yy, half - 92, 13, DIM, c, R + NUM) + tx(qx, yy, half - 20, 13, DIM, mm, R + NUM); }).join(''));
  const rx = x + left + 24, rw = px + pw - 20 - rx;
  card(rx, py + 20, rw, 52, mag(rx + 20, py + 38, DIM) + box(rx + 48, py + 36, 2, 20, `background:${A}`));
  const cols = Math.floor(rw / 150), cell = rw / cols;
  for (let i = 0; i < cols * Math.floor((ph - 110) / 140); i++) {
    const [n, src] = app(i), cx = rx + (i % cols) * cell, cy = py + 92 + Math.floor(i / cols) * 140;
    s += (i === 0 ? box(cx + 6, cy, cell - 12, 132, `background:${CARD};border-radius:18px`) : '') + img(src, cx + cell / 2 - 36, cy + 20, 72) + tx(cx + 8, cy + 112, cell - 16, 14, FG, n, C);
  }
  page('look-c-shell', 'C: shell', s, '#08080a');
}

// A, revised after the references (the OLED Firefox theme, GitComet, Quiet.md, macOS grouped lists): pure black, three
// levels of text, the groups told apart by headings and either hairlines (A1) or faint plates (A2).
for (const [id, title, plates] of [['look-a1-lines', 'A1: hairlines', false], ['look-a2-groups', 'A2: groups', true]]) {
  const TEXT = '#d6d5da', MID = '#949297', LOW = '#67656b', HAIR = '#242326', PLATE = '#111013', TRACK = '#29272b', BRIGHT = '#f4f4f6';
  const PATHS = {
    wifi: 'M1.5 6a9.5 9.5 0 0 1 13 0M4 8.8a6 6 0 0 1 8 0M6.6 11.5a2.5 2.5 0 0 1 2.8 0',
    bt: 'M4.5 5l7 6-3.5 3V2l3.5 3-7 6', vol: 'M2 6h3l3.5-3v10L5 10H2zM11 5.5a4 4 0 0 1 0 5',
    sun: 'M8 5.2a2.8 2.8 0 1 0 0 5.6a2.8 2.8 0 1 0 0-5.6M8 1v1.8M8 13.2V15M1 8h1.8M13.2 8H15M3 3l1.3 1.3M11.7 11.7L13 13M3 13l1.3-1.3M11.7 4.3L13 3',
    bat: 'M1.5 5h11v6h-11zM14.5 7v2M3.5 7h6v2h-6z', mem: 'M2 4.5h12v6H2zM5 10.5V13M8 10.5V13M11 10.5V13',
    swap: 'M3 6h10l-3-3M13 10H3l3 3', disk: 'M2 3h12v10H2zM2 9.5h12M11 11.3h1', io: 'M5 2v11M2.5 10.5L5 13l2.5-2.5M11 14V3M8.5 5.5L11 3l2.5 2.5',
    cpu: 'M4 4h8v8H4zM6.5 1.5V4M9.5 1.5V4M6.5 12v2.5M9.5 12v2.5M1.5 6.5H4M1.5 9.5H4M12 6.5h2.5M12 9.5h2.5',
  };
  const icon = (name, x, y, color = MID) => `<svg style="${abs(x, y - 8, 16, 16)}" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="${color}" stroke-width="1.3"><path d="${PATHS[name]}"/></svg>`;
  const cw = 430, gap = 120, cols = 6, cell = 150, x0 = Math.round((W - cw - gap - cols * cell) / 2);
  const pad = plates ? 16 : 0, inner = cw - 2 * pad, ix = x0 + pad, vx = ix + 136, vw = inner - 136;
  let s = tx(x0 - 6, 124, cw, 104, BRIGHT, '14:07', 'font-weight:200;letter-spacing:-2px;') + tx(x0, 204, cw, 17, MID, 'Saturday, 12 December');
  let y = 250, body = '';
  // A group: its heading, then what `draw` adds from `y` on (rows are centred on `y`).
  const group = (name, draw, note = '') => {
    s += tx(x0, y, 200, 12, LOW, name, 'font-weight:600;') + tx(x0, y, cw, 12, LOW, note, R + NUM);
    y += 16; const from = y; body = ''; y += 18; draw(); y -= 12;
    s += plates ? box(x0, from, cw, y - from, `background:${PLATE}`) : box(x0, from, cw, 1, `background:${HAIR}`);
    s += body; y += 30;
  };
  const label = (i, name) => icon(i, ix, y) + tx(ix + 28, y, 108, 13, MID, name);
  const row = (i, name, value, note = '') => { body += label(i, name) + tx(vx, y, vw, 13, TEXT, value, NUM) + tx(vx, y, vw, 12, LOW, note, R + NUM); y += 30; };
  group('Status', () => {
    row('wifi', 'Wi-Fi', 'Homelab 5G', '−52 dBm · 5.2 GHz'); row('bt', 'Bluetooth', 'WH-1000XM4', '80%'); row('vol', 'Volume', '74%', 'mic off');
    row('sun', 'Brightness', '60%'); row('bat', 'Battery', '82%', '4 h 10 m · 7.2 W');
  });
  group('Storage', () => {
    const meter = (i, name, value, f) => { body += label(i, name) + box(vx, y - 2, 140, 4, `background:${TRACK}`) + box(vx, y - 2, Math.max(2, 140 * f), 4, `background:${MID}`) + tx(vx, y, vw, 12, MID, value, R + NUM); y += 30; };
    meter('mem', 'Memory', '5.1 / 15.5 GB', 0.33); meter('swap', 'Swap', '164 MB / 8 GB', 0.02); meter('disk', '/', '290 / 476 GB', 0.61); meter('disk', '/home', '750 / 916 GB', 0.82);
    row('io', 'Disk I/O', '↓ 1.2 MB/s   ↑ 84 KB/s');
  });
  group('Processor', () => {
    body += label('cpu', 'CPU') + tx(vx, y, 80, 18, BRIGHT, '12%', NUM) + tx(vx, y, vw, 12, LOW, '3.20 GHz · 54° · load 0.42', R + NUM);
    body += spark(vx, y + 16, vw, 34, MID);
    const w = (vw - 7 * 6) / 8;
    CORES.forEach((v, i) => { const x = vx + i * (w + 6); body += box(x, y + 60, w, 4, `background:${TRACK}`) + box(x, y + 60, w * v / 100, 4, `background:${MID}`) + tx(x - 4, y + 76, w + 8, 10, LOW, v + '%', C + NUM); });
    y += 108;
    body += icon('io', ix, y) + tx(ix + 28, y, 108, 13, MID, 'Network') + spark(vx, y - 12, 120, 24, MID, net) + tx(vx, y, vw, 12, TEXT, '↓ 2.4 MB/s   ↑ 38 KB/s', R + NUM); y += 30;
  });
  group('Processes', () => {
    for (const [n, c, m] of PROCS.slice(0, 4)) { body += tx(ix + 28, y, 200, 13, TEXT, n) + tx(ix, y, inner - 90, 12, MID, c, R + NUM) + tx(ix, y, inner, 12, LOW, m, R + NUM); y += 24; }
    y += 6;
  }, '412 tasks · up 3 d 4 h');
  const gx = x0 + cw + gap, sx = gx + 39, sw = cols * cell - 78;
  s += plates ? box(sx, 64, sw, 40, `background:${PLATE}`) + mag(sx + 14, 76, MID) : mag(sx, 76, MID) + box(sx, 104, sw, 1, `background:${HAIR}`);
  for (let i = 0; i < cols * 5; i++) {
    const [n, src] = app(i), cx = gx + (i % cols) * cell, cy = 144 + Math.floor(i / cols) * 168;
    s += (i === 0 ? box(cx + 9, cy, cell - 18, 136, `background:${plates ? '#1d1b1f' : PLATE}`) : '') + img(src, cx + 39, cy + 18, 72) + tx(cx + 8, cy + 114, cell - 16, 13, i === 0 ? BRIGHT : TEXT, n, C);
  }
  page(id, title, s, '#000');
}
// A1 made easier to read: brighter and heavier text, thick bright bars, the processor as one compact widget, and more
// of the screen used.
for (const [id, title, plates] of [['look-a3-solid', 'A3: solid', false]]) {
  const TEXT = '#ecebef', MID = '#bab8be', LOW = '#8f8d94', HAIR = '#353339', PLATE = '#18171b', TRACK = '#343238', BRIGHT = '#ffffff';
  const W5 = 'font-weight:500;';
  const PATHS = {
    wifi: 'M1.5 6a9.5 9.5 0 0 1 13 0M4 8.8a6 6 0 0 1 8 0M6.6 11.5a2.5 2.5 0 0 1 2.8 0',
    bt: 'M4.5 5l7 6-3.5 3V2l3.5 3-7 6', vol: 'M2 6h3l3.5-3v10L5 10H2zM11 5.5a4 4 0 0 1 0 5',
    sun: 'M8 5.2a2.8 2.8 0 1 0 0 5.6a2.8 2.8 0 1 0 0-5.6M8 1v1.8M8 13.2V15M1 8h1.8M13.2 8H15M3 3l1.3 1.3M11.7 11.7L13 13M3 13l1.3-1.3M11.7 4.3L13 3',
    bat: 'M1.5 5h11v6h-11zM14.5 7v2M3.5 7h6v2h-6z', mem: 'M2 4.5h12v6H2zM5 10.5V13M8 10.5V13M11 10.5V13',
    swap: 'M3 6h10l-3-3M13 10H3l3 3', disk: 'M2 3h12v10H2zM2 9.5h12M11 11.3h1', io: 'M5 2v11M2.5 10.5L5 13l2.5-2.5M11 14V3M8.5 5.5L11 3l2.5 2.5',
    cpu: 'M4 4h8v8H4zM6.5 1.5V4M9.5 1.5V4M6.5 12v2.5M9.5 12v2.5M1.5 6.5H4M1.5 9.5H4M12 6.5h2.5M12 9.5h2.5',
  };
  const icon = (name, x, y, color = MID) => `<svg style="${abs(x, y - 8, 16, 16)}" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="${color}" stroke-width="1.5"><path d="${PATHS[name]}"/></svg>`;
  const cw = 530, gap = 90, cols = 7, cell = 158, x0 = Math.round((W - cw - gap - cols * cell) / 2);
  const pad = plates ? 16 : 0, inner = cw - 2 * pad, ix = x0 + pad, vx = ix + 140, vw = inner - 140;
  let s = tx(x0 - 6, 100, cw, 112, BRIGHT, '14:07', 'font-weight:300;letter-spacing:-2px;') + tx(x0, 184, cw, 19, MID, 'Saturday, 12 December', W5);
  let y = 232, body = '';
  // A group: its heading, then what `draw` adds from `y` on (rows are centred on `y`).
  const group = (name, draw, note = '') => {
    s += tx(x0, y, 200, 13, LOW, name, 'font-weight:600;') + tx(x0, y, cw, 13, LOW, note, R + NUM);
    y += 16; const from = y; body = ''; y += 18; draw(); y -= 12;
    s += plates ? box(x0, from, cw, y - from, `background:${PLATE}`) : box(x0, from, cw, 1, `background:${HAIR}`);
    s += body; y += 28;
  };
  const label = (i, name) => icon(i, ix, y) + tx(ix + 28, y, 110, 14, MID, name, W5);
  const row = (i, name, value, note = '') => { body += label(i, name) + tx(vx, y, vw, 14, TEXT, value, W5 + NUM) + tx(vx, y, vw, 13, LOW, note, R + NUM); y += 30; };
  group('Status', () => {
    row('wifi', 'Wi-Fi', 'Homelab 5G', '−52 dBm · 5.2 GHz'); row('bt', 'Bluetooth', 'WH-1000XM4', '80%'); row('vol', 'Volume', '74%', 'mic off');
    row('sun', 'Brightness', '60%'); row('bat', 'Battery', '82%', '4 h 10 m · 7.2 W');
  });
  group('Storage', () => {
    const meter = (i, name, value, f) => { const bw = Math.round((vw - 16) / 2); body += label(i, name) + box(vx, y - 4, bw, 8, `background:${TRACK}`) + box(vx, y - 4, Math.max(3, bw * f), 8, `background:${TEXT}`) + tx(vx, y, vw, 13, TEXT, value, R + W5 + NUM); y += 30; };
    meter('mem', 'Memory', '5.1 / 15.5 GB', 0.33); meter('swap', 'Swap', '164 MB / 8 GB', 0.02); meter('disk', '/', '290 / 476 GB', 0.61); meter('disk', '/home', '750 / 916 GB', 0.82);
    row('io', 'Disk I/O', '↓ 1.2 MB/s   ↑ 84 KB/s');
  });
  group('Processor', () => {
    body += label('cpu', 'CPU') + tx(vx, y, 80, 20, BRIGHT, '12%', W5 + NUM) + tx(vx, y, vw, 13, LOW, '3.20 GHz · 54° · load 0.42', R + NUM);
    y += 26;
    const half = Math.round((vw - 16) / 2), w = (half - 7 * 4) / 8;
    body += spark(vx, y, half, 44, TEXT, wave, '#ffffff1c');
    CORES.forEach((v, i) => { const x = vx + half + 16 + i * (w + 4), bh = Math.max(3, Math.round(44 * v / 100)); body += box(x, y, w, 44, `background:${TRACK}`) + box(x, y + 44 - bh, w, bh, `background:${TEXT}`) + tx(x - 3, y + 56, w + 6, 10, LOW, v, C + NUM); });
    y += 90;
    body += icon('io', ix, y) + tx(ix + 28, y, 110, 14, MID, 'Network', W5) + spark(vx, y - 16, half, 32, TEXT, net, '#ffffff1c') + tx(vx, y, vw, 13, TEXT, '↓ 2.4 MB/s   ↑ 38 KB/s', R + W5 + NUM); y += 34;
  });
  group('Processes', () => {
    for (const [n, c, m] of PROCS.slice(0, 6)) { body += tx(ix + 28, y, 220, 14, TEXT, n, W5) + tx(ix, y, inner - 100, 13, MID, c, R + NUM) + tx(ix, y, inner, 13, MID, m, R + NUM); y += 25; }
    y += 6;
  }, '412 tasks · up 3 d 4 h');
  const gx = x0 + cw + gap, sx = gx + 39, sw = cols * cell - 79;
  s += plates ? box(sx, 64, sw, 40, `background:${PLATE}`) + mag(sx + 14, 76, MID) : mag(sx, 52, TEXT) + box(sx, 80, sw, 1, `background:${HAIR}`);
  for (let i = 0; i < cols * 5; i++) {
    const [n, src] = app(i), cx = gx + (i % cols) * cell, cy = 108 + Math.floor(i / cols) * 186;
    s += (i === 0 ? box(cx + 8, cy, cell - 16, 156, `background:${plates ? '#1d1b1f' : PLATE}`) : '') + img(src, cx + 39, cy + 22, 80) + tx(cx + 8, cy + 130, cell - 16, 14, i === 0 ? BRIGHT : TEXT, n, C + W5);
  }
  page(id, title, s, '#000');
}
}
