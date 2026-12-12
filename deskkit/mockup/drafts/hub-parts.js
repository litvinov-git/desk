// Not a draft: the pieces the hub drafts share (clock, stats), as HTML builders, so that the hub page is made of exactly
// what the clock and system-stats drafts show.
// egui draws Inter narrower than Chrome at large sizes (9% at 96 pt, 2.7% at 15), so the draft's text is that much
// smaller than egui's points (the row heights are egui's: 1.2 of the time, 1.25 of the date).
const HUB = {
  clock(time = '14:07', date = 'Saturday, 12 December', size = 160) {
    const small = Math.min(26, Math.max(15, Math.round(size * 0.14)));
    return `<div data-el="clock" style="font-optical-sizing:none;display:flex;flex-direction:column;align-items:center"><span data-el="time" style="font-size:${size * 0.906}px;line-height:${size * 1.2}px">${time}</span><span data-el="date" class="soft" style="font-size:${small * 0.973}px;line-height:${small * 1.25}px">${date}</span></div>`;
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
