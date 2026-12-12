{
// The compositor's password prompt: a 560 column in the middle of the screen (deskkit/ui/src/grant.rs). Labels 110 wide.
// Coordinates are the window's, as in a layout spec; the page starts 8 in.
const at = (x, y, w, extra = '') => `position:absolute;left:${x - 8}px;top:${y - 8}px;width:${w}px;font-size:16px;line-height:19px;white-space:nowrap;${extra}`;
const row = (y, label, value) =>
  `<div data-el="label" style="${at(170, y, 110, 'color:var(--secondary)')}">${label}</div>` +
  `<div data-el="value" style="${at(280, y, 450)}">${value}</div>`;
const dots = [395, 415, 435, 455, 475, 495].map(x =>
  `<span data-el="dot" style="position:absolute;left:${x - 8}px;top:259px;width:10px;height:10px;background:var(--text)"></span>`).join('');
draft({ id: 'grant-prompt', title: 'Grant prompt', html:
  `<div data-el="title" style="${at(170, 17, 560, 'font-size:28px;line-height:34px;text-align:center')}">Allow access?</div>` +
  row(73, 'Asked by', '/usr/bin/cctl (process 4121)') +
  row(104, 'Says it runs', '/usr/bin/claude') +
  row(135, 'Access', 'see the windows, take screenshots, press keys, manage<br>windows, start programs') +
  row(185, 'Lasts', 'until it exits or is revoked, and covers everything it starts') +
  `<div data-el="field" style="position:absolute;left:242px;top:236px;width:400px;height:56px;background:var(--surface);border:1px solid var(--outline)"></div>` +
  dots +
  `<div data-el="layout" style="${at(250, 316, 200, 'color:var(--secondary)')}">English (US)</div>` +
  `<div data-el="hint" style="${at(170, 388, 560, 'color:var(--secondary);text-align:center')}">Enter allows · Esc refuses</div>` });
}
