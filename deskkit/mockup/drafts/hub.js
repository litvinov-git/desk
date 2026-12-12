// The hub: the clock large on top, the search in a column under it, the apps as tiles across the whole width, the stats
// at the foot. The search field has no underline here: the specimen is drawn without the keyboard.
// The numbers are `deskkit::hub::slots` and `TILES`. The tool shows it at 1280x720; `compare` at the size
// it is given (?size=WxH).
{
const [W, H] = (Q.get('size') ?? '1280x720').split('x').map(Number);
// The gallery's window leaves 16 on every side.
const w = W - 32, h = H - 32;
const time = Math.min(200, Math.max(48, Math.round(Math.min(h * 0.17, w * 0.25))));
const date = Math.min(26, Math.max(15, Math.round(time * 0.14)));
const air = Math.round(h * 0.03);
const clockH = time * 1.2 + date * 1.25;
const top = air + clockH + air;
const column = Math.min(w, 480);
// grid.rs: columns = floor((w + gap) / (140 + gap)), side = floor((w - 2 - gap*(cols-1)) / cols); the picture is 0.75 of the
// side, then 6 of air, the name and the description (16 each); rows are a picture and 48 + 3 apart.
const cols = Math.max(1, Math.floor((w + 8) / 148));
const side = Math.floor((w - 2 - 8 * (cols - 1)) / cols), pic = Math.round(side * 0.75);
const apps = [['Calculator', 'Do the sums'], ['Files', 'Browse the file system'], ['Firefox', 'Web browser'],
  ['GNU Image Manipulation Program', 'Create images and edit photographs'], ['mpdgrid', 'Music player for mpd'],
  ['Settings', 'Sound, network, display'], ['Telegram', 'Messaging'], ['Terminal', 'rio, a GPU terminal emulator'], ['Zed', '']];
const cut = 'height:16px;line-height:16px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis';
const gridH = h - 20 - 8 - (top + 44);
const count = Math.min(apps.length * 5, cols * Math.ceil(gridH / (pic + 51)));
const tiles = Array.from({ length: count }, (_, i) => {
  const [name, desc] = apps[i % apps.length];
  // The icons stand as discs; the last app has none and shows its initial.
  const icon = i % apps.length < apps.length - 1
    ? `<div data-el="app-icon" style="width:64px;height:64px;border-radius:50%;background:var(--secondary)"></div>`
    : `<div data-el="initial" class="weak" style="font-size:47px">${name[0]}</div>`;
  return `<div data-el="tile" style="text-align:center;min-width:0;height:${pic + 43}px"><div data-el="tile-picture" style="width:${side}px;height:${pic}px;display:flex;align-items:center;justify-content:center">${icon}</div><div style="height:6px"></div>
<div data-el="name" style="${cut};width:${side}px">${name}</div><div class="weak" data-el="sub" style="${cut};width:${side}px">${desc}</div></div>`;
}).join('');
const mag = `<svg data-el="icon" width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="var(--secondary)" stroke-width="1"><circle cx="6" cy="6" r="4.5"/><line x1="9.3" y1="9.3" x2="12.5" y2="12.5"/></svg>`;
draft({ id: 'hub', w: W, h: H, title: 'Hub', html: `<div style="position:relative;flex:1">
<div style="position:absolute;left:0;right:0;top:${air}px;display:flex;justify-content:center">${HUB.clock('14:07', 'Saturday, 12 December', time)}</div>
<div data-el="field" style="position:absolute;left:${(w - column) / 2}px;width:${column}px;top:${top}px;height:36px;display:flex;align-items:center;gap:8px;padding:0 2px">${mag}</div>
<div data-el="grid" style="position:absolute;left:0;top:${top + 44}px;width:${w}px;height:${gridH}px;overflow:hidden;display:grid;grid-template-columns:repeat(${cols},${side}px);grid-auto-rows:${pic + 43}px;gap:8px;align-content:start">${tiles}</div>
<div style="position:absolute;left:0;right:0;bottom:0;display:flex;justify-content:center">${HUB.stats()}</div></div>` });
}
