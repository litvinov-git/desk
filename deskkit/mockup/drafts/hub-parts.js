// Not a draft: the pieces the hub drafts share (clock, the machine's panel), as HTML builders, so that the hub page is made
// of exactly what the clock and system-stats drafts show.
// egui draws Inter narrower than Chrome at large sizes (9% at 96 pt, 2.7% at 15), so the draft's text is that much
// smaller than egui's points (the row heights are egui's: 1.2 of the time, 1.25 of the date).
const HUB = {
  clock(time = '14:07', date = 'Saturday, 12 December', size = 160) {
    const small = Math.min(26, Math.max(15, Math.round(size * 0.14)));
    return `<div data-el="clock" style="font-optical-sizing:none;display:flex;flex-direction:column;align-items:center"><span data-el="time" style="font-size:${size * 0.906}px;line-height:${size * 1.2}px">${time}</span><span data-el="date" class="soft" style="font-size:${small * 0.973}px;line-height:${small * 1.25}px">${date}</span></div>`;
  },
  // deskkit::monitor on fake data, `w` x `h` points at (0, 0) of its container. The same numbers as monitor.rs.
  panel(w, h) {
    const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
    const two = w >= 640 && w > h * 1.2;
    const colw = two ? Math.floor((w - 24) / 2) : w;
    const time = Math.round(clamp(Math.min(colw * 0.2, h * (two ? 0.17 : 0.11)), 40, 128));
    const graph = Math.round(clamp(h * (two ? 0.14 : 0.1), 32, 160));
    const cores = [34, 8, 61, 5, 12, 22, 3, 18];
    const hist = (n, f) => Array.from({ length: n }, (_, i) => clamp(f(i), 0, 1));
    const cpu = hist(60, i => 0.14 + 0.1 * Math.sin(i / 3) + 0.08 * Math.sin(i / 1.3) + (i > 38 && i < 46 ? 0.45 : 0));
    const down = hist(60, i => (i > 20 && i < 34 ? 0.8 : 0.06) + 0.1 * Math.abs(Math.sin(i)));
    const up = hist(60, i => 0.05 + 0.3 * Math.abs(Math.sin(i / 5)));
    const small = 'font-size:11px', mono = 'font-family:var(--mono);font-size:11px';
    const bars = (data, gw, gh) => {
      const step = gw / 60;
      return `<div data-el="graph" style="position:relative;width:${gw}px;height:${gh}px;border-bottom:1px solid var(--outline)">` +
        data.map((v, i) => { const bh = Math.max(1, Math.round(v * (gh - 1))), x = Math.round(i * step);
          return `<div style="position:absolute;left:${x}px;bottom:0;width:${Math.max(1, Math.round((i + 1) * step) - x - 1)}px;height:${bh}px;background:var(--surface_active);border-top:1px solid var(--secondary)"></div>`; }).join('') + '</div>';
    };
    const bar = (frac, grow = 'flex:1') => `<div data-el="bar" style="${grow};height:3px;background:var(--outline);position:relative"><div style="position:absolute;left:0;top:0;height:3px;width:${(frac * 100).toFixed(1)}%;background:var(--secondary)"></div></div>`;
    const head = (name, value) => `<div data-el="head" style="display:flex;justify-content:space-between;align-items:center;height:18px"><span class="strong" style="${small}">${name}</span><span class="weak" style="${mono};white-space:pre">${value}</span></div>`;
    const meter = (label, frac, value) => `<div data-el="meter" style="display:flex;align-items:center;gap:8px;height:18px"><span class="soft" style="width:64px;flex:none;white-space:nowrap;overflow:hidden;${small}">${label}</span>${bar(frac)}<span class="weak" style="width:150px;flex:none;text-align:right;white-space:nowrap;${mono}">${value}</span></div>`;
    const ncols = colw >= 420 ? 4 : 2, rows = Math.ceil(cores.length / ncols);
    const coreW = Math.floor((colw - 16 * (ncols - 1)) / ncols);
    const coreGrid = `<div data-el="cores" style="display:grid;grid-auto-flow:column;grid-template-rows:repeat(${rows},14px);grid-template-columns:repeat(${ncols},${coreW}px);column-gap:16px;margin-top:4px">` +
      cores.map((v, i) => `<div data-el="core" style="display:flex;align-items:center;gap:6px;height:14px"><span class="weak" style="width:14px;flex:none;${mono}">${i}</span>${bar(v / 100)}<span class="weak" style="width:30px;flex:none;text-align:right;${mono}">${v}%</span></div>`).join('') + '</div>';
    const procs = [['firefox', '8.2%', '1.4 GB'], ['rio', '3.1%', '212 MB'], ['compositor', '1.7%', '96 MB'], ['Isolated Web Co', '1.2%', '640 MB'],
      ['mpd', '0.6%', '38 MB'], ['Telegram', '0.4%', '410 MB'], ['mpdgrid', '0.3%', '122 MB'], ['hub', '0.2%', '71 MB'], ['pipewire', '0.2%', '24 MB'],
      ['Xwayland', '0.1%', '88 MB'], ['iwd', '0.0%', '9 MB'], ['dbus-broker', '0.0%', '6 MB'], ['systemd', '0.0%', '14 MB'], ['wireplumber', '0.0%', '19 MB'], ['mako', '0.0%', '12 MB'], ['ssh-agent', '0.0%', '5 MB']];
    const gap = 14, half = Math.floor((colw - 8) / 2);
    const sections = [
      { h: time * 1.2 + Math.min(26, Math.max(15, Math.round(time * 0.14))) * 1.25, html: HUB.clock('14:07', 'Saturday, 12 December', time) },
      { h: 18 + graph + 4 + rows * 14, html: head('CPU', '12%  3.20 GHz  54°C  load 0.42') + bars(cpu, colw, graph) + coreGrid },
      { h: 54, html: head('Memory', '') + meter('ram', 0.33, '5.1 GB / 15.5 GB') + meter('swap', 0.02, '164 MB / 8.0 GB') },
      { h: 54, html: head('Disks', 'read 1.2 MB/s  write 84 KB/s') + meter('/', 0.61, '290 GB / 476 GB') + meter('/home', 0.82, '750 GB / 916 GB') },
      { h: 18 + 32 + 14, html: head('Network', '') + `<div style="display:flex;gap:8px">` + [['down', '2.4 MB/s', down], ['up', '38 KB/s', up]].map(([n, v, d]) =>
          `<div style="width:${half}px">${bars(d, half, 32)}<div style="display:flex;justify-content:space-between;height:14px;align-items:center"><span class="weak" style="${small}">${n}</span><span class="weak" style="${mono}">${v}</span></div></div>`).join('') + '</div>' },
      { h: 18, html: meter('battery', 0.82, '82%  7.2 W  4 h 10 m') },
    ];
    let cols = two ? [sections.slice(0, 3), sections.slice(3)] : [sections];
    const out = cols.map((list, c) => {
      let y = 0, html = '';
      for (const s of list) {
        if (y + s.h > h) continue;
        html += `<div data-el="section" style="position:absolute;left:0;top:${y}px;width:${colw}px;height:${s.h}px">${s.html}</div>`;
        y += s.h + gap;
      }
      // The processes take what is left of the last column: as many rows of 16 as fit.
      if (c === cols.length - 1) {
        const n = Math.min(procs.length, Math.floor((h - y - 18) / 16));
        if (n >= 3) html += `<div data-el="processes" style="position:absolute;left:0;top:${y}px;width:${colw}px">${head('Processes', '412 tasks  up 3 d 4 h')}` +
          procs.slice(0, n).map(([p, c, m]) => `<div data-el="process" style="display:flex;align-items:center;gap:8px;height:16px"><span class="soft" style="flex:1;${small}">${p}</span><span class="weak" style="width:48px;text-align:right;${mono}">${c}</span><span class="weak" style="width:64px;text-align:right;${mono}">${m}</span></div>`).join('') + '</div>';
      }
      return `<div style="position:absolute;left:${c * (colw + 24)}px;top:0;width:${colw}px;height:${h}px">${html}</div>`;
    }).join('');
    return `<div data-el="panel" style="position:relative;width:${w}px;height:${h}px">${out}</div>`;
  },
};
