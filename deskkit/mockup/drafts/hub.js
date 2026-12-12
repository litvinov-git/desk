// The hub: the player's split view (deskkit::layout::side_panel). Left (top in a tall window) the clock and the machine,
// where the player has Now playing; in the rest the search and the apps as tiles. The search field has no underline here:
// the specimen is drawn without the keyboard. The tool shows it at 1280x720; `compare` at the size it is given (?size=WxH).
{
const [W, H] = (Q.get('size') ?? '1280x720').split('x').map(Number);
// The gallery's window leaves 16 on every side.
const w = W - 32, h = H - 32, wide = w > h;
// layout.rs `size`: half, or less to fit a cover (page.rs `tall_cover`, BELOW_COVER = 240).
const tall = (a, b) => Math.min(a, b * 0.55, Math.max(b - 240, b * 0.3));
let side;
if (wide) side = w / 2 - 15 <= h - 15 ? Math.min(Math.max(tall(w / 2 - 15, h - 15) + 15, 300), w / 2) : w / 2;
else side = w - 30 > h / 2 - 15 ? Math.min(h / 2, (w - 30) / 2 + 15) : h / 2;
side = Math.round(side);
const panel = wide ? { x: 15, y: 15, w: side - 15, h: h - 30 } : { x: 15, y: 15, w: w - 30, h: side - 15 };
// The apps' page: a margin of 15, 2 less on the right (grid::SPARE).
const main = wide ? { x: side + 15, y: 15, w: w - side - 28, h: h - 30 } : { x: 15, y: side + 15, w: w - 28, h: h - side - 30 };
const column = Math.min(main.w, 480);
// grid.rs: columns = floor((w + gap) / (140 + gap)), side = floor((w - 2 - gap*(cols-1)) / cols); the picture is 0.75 of the
// side, then 6 of air, the name and the description (16 each); rows are a picture and 48 + 3 apart.
const cols = Math.max(1, Math.floor((main.w + 8) / 148));
const tile = Math.floor((main.w - 2 - 8 * (cols - 1)) / cols), pic = Math.round(tile * 0.75);
const apps = [['Calculator', 'Do the sums'], ['Files', 'Browse the file system'], ['Firefox', 'Web browser'],
  ['GNU Image Manipulation Program', 'Create images and edit photographs'], ['mpdgrid', 'Music player for mpd'],
  ['Settings', 'Sound, network, display'], ['Telegram', 'Messaging'], ['Terminal', 'rio, a GPU terminal emulator'], ['Zed', '']];
const cut = 'height:16px;line-height:16px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis';
const gridH = main.h - 44;
const count = Math.min(apps.length * 5, cols * Math.ceil(gridH / (pic + 51)));
const tiles = Array.from({ length: count }, (_, i) => {
  const [name, desc] = apps[i % apps.length];
  // The icons stand as discs; the last app has none and shows its initial.
  const icon = i % apps.length < apps.length - 1
    ? `<div data-el="app-icon" style="width:64px;height:64px;border-radius:50%;background:var(--secondary)"></div>`
    : `<div data-el="initial" class="weak" style="font-size:47px">${name[0]}</div>`;
  return `<div data-el="tile" style="text-align:center;min-width:0;height:${pic + 43}px"><div data-el="tile-picture" style="width:${tile}px;height:${pic}px;display:flex;align-items:center;justify-content:center">${icon}</div><div style="height:6px"></div>
<div data-el="name" style="${cut};width:${tile}px">${name}</div><div class="weak" data-el="sub" style="${cut};width:${tile}px">${desc}</div></div>`;
}).join('');
const mag = `<svg data-el="icon" width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="var(--secondary)" stroke-width="1"><circle cx="6" cy="6" r="4.5"/><line x1="9.3" y1="9.3" x2="12.5" y2="12.5"/></svg>`;
draft({ id: 'hub', w: W, h: H, title: 'Hub', html: `<div style="position:relative;flex:1">
<div style="position:absolute;left:${panel.x}px;top:${panel.y}px">${HUB.panel(panel.w, panel.h)}</div>
<div data-el="field" style="position:absolute;left:${main.x + (main.w - column) / 2}px;width:${column}px;top:${main.y}px;height:36px;display:flex;align-items:center;gap:8px;padding:0 2px">${mag}</div>
<div data-el="grid" style="position:absolute;left:${main.x}px;top:${main.y + 44}px;width:${main.w}px;height:${gridH}px;overflow:hidden;display:grid;grid-template-columns:repeat(${cols},${tile}px);grid-auto-rows:${pic + 43}px;gap:8px;align-content:start">${tiles}</div></div>` });
}
