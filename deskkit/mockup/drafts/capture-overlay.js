{
// The screenshot overlay while a region is chosen (deskkit/ui/src/capture.rs): the frozen picture (stand-in blocks)
// dimmed to 0.4 outside the region, a 1px frame just outside it, and the guide's pills at the bottom, in 17px text.
// Coordinates are the window's, as in a layout spec; the page starts 8 in and the specimen's area is 16..884 by 16..404.
const box = (el, x, y, w, h, style) => `<div data-el="${el}" style="position:absolute;left:${x - 8}px;top:${y - 8}px;width:${w}px;height:${h}px;${style}"></div>`;
const picture = [
  box('picture', 16, 16, 868, 388, 'background:#404858'),
  box('window', 36, 36, 420, 340, 'background:#c9a09a'),
  box('window', 476, 36, 380, 340, 'background:#98c49c'),
].join('');
// The dim is the window colour at 153 of 255, above, below, left and right of the region (216,106 440x200).
const dim = 'background:color-mix(in srgb, var(--window) 60%, transparent)';
const shade = [
  box('dim', 16, 16, 868, 90, dim), box('dim', 16, 306, 868, 98, dim),
  box('dim', 16, 106, 200, 200, dim), box('dim', 656, 106, 228, 200, dim),
].join('');
const e = (key, name) => key.toLowerCase() === name[0].toLowerCase()
  ? `<span class="e" data-el="entry"><u>${name[0]}</u>${name.slice(1)}</span>`
  : `<span class="e" data-el="entry"><u>${key}</u> ${name}</span>`;
// The guide's pills at the bottom, each on the window's colour to be read over the picture.
const bar = `<div data-el="bar" style="position:absolute;left:8px;width:868px;top:${404 - 24 - 28 - 8}px;font-size:17px">` +
  `<style>[data-el=bar] .e { background:var(--window) }</style>` +
  `<div class="guide">${e('W', 'Window')}${e('R', 'Region')}</div></div>`;
draft({ id: 'capture-overlay', title: 'Screenshot overlay', html:
  picture + shade + box('frame', 215, 105, 442, 202, 'border:1px solid var(--text)') + bar });
}
