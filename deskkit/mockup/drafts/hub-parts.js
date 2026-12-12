// Not a draft: the pieces the hub drafts share (app results, clock, stats), as HTML builders, so that the three
// arrangements (hub-centred, hub-split, hub-corner) are made of exactly what app-results, clock and system-stats show.
// egui draws Inter 9% narrower than Chrome at 96 pt (2.7% at 15), so the draft's time is 87px and its date 14.6px for what
// egui draws as 96 and 15 pt (row heights are 115.2 and 18.75 either way).
// Sizes: the time 96, the date 15, a result's name 13 and its description 0.85 of the body, as egui draws them.
const HUB = {
  mag: `<svg data-el="icon" width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="var(--secondary)" stroke-width="1"><circle cx="6" cy="6" r="4.5"/><line x1="9.3" y1="9.3" x2="12.5" y2="12.5"/></svg>`,
  apps: [['Firefox', 'Web browser'], ['Files', 'Browse the file system'], ['Terminal', 'rio, a GPU terminal emulator'],
    ['Telegram', 'Messaging with a very long description that has to be cut where the row ends and not a pixel later'],
    ['mpdgrid', 'Music player for mpd'], ['Calculator', 'Do the sums'], ['Settings', 'Sound, network, display']],
  /** The search field with the query and the results; `width` is the column's. */
  search(query = '', n = 5, width = 480) {
    const rows = HUB.apps.slice(0, n).map(([name, desc], i) =>
      `<div data-el="result" class="${i === 0 ? 'fill-hover' : ''}" style="height:44px;display:flex;align-items:center;gap:12px;padding:0 8px"><div data-el="app-icon" style="width:28px;height:28px;flex:none;background:var(--surface_active)"></div><div style="min-width:0;flex:1;display:flex;flex-direction:column;gap:1px"><span data-el="app-name" class="soft" style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${name}</span><span data-el="app-desc" class="weak" style="font-size:calc(var(--body)*0.85);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${desc}</span></div></div>`).join('');
    return `<div data-el="search" style="width:${width}px"><div data-el="field" style="height:36px;border-bottom:1px solid var(--text);display:flex;align-items:center;gap:8px;padding:0 2px">${HUB.mag}<span data-el="query">${query}</span><span data-el="caret" style="width:1px;height:16px;background:var(--text);margin-left:-8px"></span></div><div data-el="results" style="margin-top:8px">${rows}</div></div>`;
  },
  clock(time = '14:07', date = 'Saturday, 12 December', align = 'center') {
    return `<div data-el="clock" style="font-optical-sizing:none;display:flex;flex-direction:column;align-items:${align === 'center' ? 'center' : 'flex-start'}"><span data-el="time" style="font-size:87px;line-height:115.2px">${time}</span><span data-el="date" class="weak" style="font-size:14.6px;line-height:18.75px">${date}</span></div>`;
  },
  stat(label, value, frac) {
    return `<div data-el="stat" style="display:flex;align-items:center;gap:8px;height:20px"><span data-el="stat-label" class="weak" style="font-size:calc(var(--body)*0.85)">${label}</span><span data-el="stat-value" class="weak">${value}</span><div data-el="stat-bar" style="width:48px;height:2px;background:var(--outline);position:relative"><div data-el="stat-fill" style="position:absolute;left:0;top:0;height:2px;width:${(48 * frac).toFixed(1)}px;background:var(--secondary)"></div></div></div>`;
  },
  // deskkit::battery, unplugged: the percentage, then a 28x14 gauge with its 2x6 nub. (Plugged, egui adds a bolt.)
  battery(percent) {
    return `<div data-el="battery" style="display:flex;align-items:center;gap:8px;height:20px"><span data-el="battery-value" class="weak">${percent}%</span><div style="display:flex;align-items:center"><div data-el="battery-gauge" style="box-sizing:border-box;width:28px;height:14px;border:1px solid var(--secondary);position:relative"><div style="position:absolute;left:2px;top:2px;height:8px;width:${(22 * percent / 100).toFixed(1)}px;background:var(--secondary)"></div></div><div style="width:2px;height:6px;background:var(--secondary)"></div></div></div>`;
  },
  stats() {
    return `<div data-el="stats" style="display:flex;gap:28px;align-items:center;height:20px">${HUB.stat('CPU', '12%', 0.12)}${HUB.stat('RAM', '5.1 GB', 0.32)}${HUB.battery(82)}</div>`;
  },
};
