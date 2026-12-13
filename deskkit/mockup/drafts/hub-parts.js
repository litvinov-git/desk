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
    const colw = two ? Math.floor((w - 16) / 2) : w;
    const dense = h < 860;
    const pad = dense ? 10 : 12, gap = dense ? 6 : 8;
    const time = Math.round(clamp(Math.min(colw * 0.22, h * (two ? 0.17 : dense ? 0.09 : 0.11)), dense ? 56 : 72, 128));
    const graph = dense ? 36 : Math.round(clamp(h * 0.09, 48, 128));
    const netg = dense ? 24 : 40, chip = dense ? 46 : 56, proc = dense ? 18 : 20;
    const hist = (f) => Array.from({ length: 60 }, (_, i) => clamp(f(i), 0, 1));
    const cpu = hist(i => 0.14 + 0.1 * Math.sin(i / 3) + 0.08 * Math.sin(i / 1.3) + (i > 38 && i < 46 ? 0.45 : 0));
    const down = hist(i => (i > 20 && i < 34 ? 0.8 : 0.06) + 0.1 * Math.abs(Math.sin(i)));
    const up = hist(i => 0.05 + 0.3 * Math.abs(Math.sin(i / 5)));
    const at = (x, y, wd, ht, extra = '') => `position:absolute;left:${x}px;top:${y}px;width:${wd}px;height:${ht}px;${extra}`;
    const t = (el, x, y, wd, size, cls, s, extra = '') => `<div data-el="${el}" class="${cls}" style="${at(x, y - 10, wd, 20, `font-size:${size}px;line-height:20px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;${extra}`)}">${s}</div>`;
    const rect = (el, x, y, wd, ht, color) => `<div data-el="${el}" style="${at(x, y, wd, ht, `background:var(--${color})`)}"></div>`;
    const bars = (data, x, y, gw, gh) => {
      const step = gw / 60;
      return rect('base', x, y + gh - 1, gw, 1, 'outline') + data.map((v, i) => { const bh = Math.max(1, Math.round(v * (gh - 1))), bx = x + Math.round(i * step), bw = Math.max(1, Math.round((i + 1) * step) - Math.round(i * step) - 1);
        return rect('column', bx, y + gh - 1 - bh, bw, bh, 'surface_active') + rect('cap', bx, y + gh - 1 - bh, bw, 1, 'secondary'); }).join('');
    };
    const bar = (x, y, wd, ht, frac) => rect('bar', x, y, wd, ht, 'outline') + rect('fill', x, y, Math.round(wd * frac), ht, 'secondary');
    const svg = (x, y, body) => `<svg data-el="icon" style="position:absolute;left:${x}px;top:${y}px" width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="var(--text)" stroke-width="1.5">${body}</svg>`;
    const ICONS = {
      wifi: [4, 8, 12, 16].map((ht, i) => `<rect x="${1 + i * 5}" y="${18 - ht}" width="3" height="${ht}" fill="var(--${i < 3 ? 'text' : 'outline'})" stroke="none"/>`).join(''),
      bluetooth: '<polyline points="5,6 14,14 10,18 10,2 14,6 5,14"/>',
      volume: '<polygon points="2,7 6,7 11,3 11,17 6,13 2,13" fill="var(--text)" stroke="none"/><polyline points="13,7 15,10 13,13"/><polyline points="15,4 19,10 15,16"/>',
      brightness: '<rect x="7" y="7" width="6" height="6" fill="var(--text)" stroke="none"/>' + [[10,1,10,4],[10,16,10,19],[1,10,4,10],[16,10,19,10],[3,3,5,5],[15,15,17,17],[17,3,15,5],[5,15,3,17]].map(([a,b,c,d]) => `<line x1="${a}" y1="${b}" x2="${c}" y2="${d}"/>`).join(''),
      battery: '<rect x="0.5" y="5.5" width="17" height="9" stroke-width="1"/><rect x="18" y="8" width="2" height="4" fill="var(--text)" stroke="none"/><rect x="3" y="8" width="10" height="4" fill="var(--text)" stroke="none"/>',
    };
    const card = (x, y, wd, ht, inner) => `<div data-el="card" style="${at(x, y, wd, ht, 'background:var(--surface);overflow:hidden')}">${inner}</div>`;
    // Two rows: the links, whose names need room, then the levels; the battery, with more to say, is the wider one.
    const rowsOfChips = [[['wifi', 'Homelab 5G', '−52 dBm · 5.2 GHz', null, 1], ['bluetooth', 'WH-1000XM4', '80% battery', null, 1]],
      [['volume', '74%', 'Mic off', 0.74, 1], ['brightness', '60%', 'Screen', 0.6, 1], ['battery', '82%', '4 h 10 m · 7.2 W', 0.82, 1.4]]];
    const chipsH = rowsOfChips.length * (chip + gap) - gap;
    const chipHtml = rowsOfChips.map((list, row) => {
      const total = list.reduce((a, c) => a + c[4], 0);
      let x = 0;
      return list.map(([icon, title, sub, level, weight], i) => {
        const wd = i === list.length - 1 ? colw - x : Math.floor((colw - gap * (list.length - 1)) * weight / total), c = chip / 2;
        const out = card(x, row * (chip + gap), wd, chip, svg(15, c - 10, ICONS[icon]) + t('title', 46, c - 8, wd - 52, 14, 'strong', title) +
          t('sub', 46, c + 9, wd - 52, 12.5, 'weak', sub) + (level === null ? '' : bar(0, chip - 2, wd, 2, level)));
        x += wd + gap;
        return out;
      }).join('');
    }).join('');
    const inner = colw - 2 * pad;
    const cores = [34, 8, 61, 5, 12, 22, 3, 100];
    let ncols = Math.max(1, Math.min(cores.length, Math.floor((inner + 12) / 68)));
    const crow = Math.ceil(cores.length / ncols); ncols = Math.ceil(cores.length / crow);
    const coreW = Math.floor((inner - 12 * (ncols - 1)) / ncols);
    const cpuH = 2 * pad + 26 + graph + 6 + crow * 28 - 4;
    const cpuHtml = card(0, 0, colw, cpuH, t('name', pad, pad + 10, 40, 14, 'strong', 'CPU') + t('total', pad + 40, pad + 10, 70, 20, 'strong', '12%') +
      t('value', pad + 110, pad + 10, inner - 110, 12, 'weak mono', '3.20 GHz  54°C  load 0.42', 'text-align:right') +
      bars(cpu, pad, pad + 26, inner, graph) + cores.map((v, i) => { const x = pad + (i % ncols) * (coreW + 12), y = pad + 26 + graph + 6 + Math.floor(i / ncols) * 28;
        return t('core', x, y + 8, 16, 12, 'weak mono', i) + t('load', x + 16, y + 8, coreW - 16, 12, 'soft mono', v + '%', 'text-align:right') + bar(x, y + 19, coreW, 4, v / 100); }).join(''));
    const meter = (x, y, wd, label, value, frac) => t('label', x, y + 9, wd, 13, 'soft', label) + t('value', x, y + 9, wd, 12, 'weak mono', value, 'text-align:right') + bar(x, y + 20, wd, 4, frac);
    const shared = colw >= 340, half = shared ? Math.floor((colw - gap) / 2) : colw, hin = half - 2 * pad;
    const rates = hin >= 250;
    const memH = 2 * pad + 22 + 2 * 30 - 6, diskH = 2 * pad + 22 + 2 * 30 - 6 + (rates ? 0 : 36);
    const bothH = shared ? Math.max(memH, diskH) : memH + gap + diskH;
    const memHtml = card(0, 0, half, shared ? bothH : memH, t('name', pad, pad + 8, hin, 14, 'strong', 'Memory') + meter(pad, pad + 22, hin, 'ram', '5.1 / 15.5 GB', 0.33) + meter(pad, pad + 52, hin, 'swap', '164 MB / 8 GB', 0.02)) +
      card(shared ? half + gap : 0, shared ? 0 : memH + gap, half, shared ? bothH : diskH, t('name', pad, pad + 8, hin, 14, 'strong', 'Disks') +
      (rates ? t('rates', pad, pad + 8, hin, 12, 'weak mono', 'read 1.2 MB/s  write 84 KB/s', 'text-align:right') : '') +
      meter(pad, pad + 22, hin, '/', '290 / 476 GB', 0.61) + meter(pad, pad + 52, hin, '/home', '750 / 916 GB', 0.82) +
      (rates ? '' : [['read', '1.2 MB/s'], ['write', '84 KB/s']].map(([n, v], i) => t('io', pad, pad + 90 + i * 18, hin, 12, 'weak', n) + t('iov', pad, pad + 90 + i * 18, hin, 12, 'weak mono', v, 'text-align:right')).join('')));
    const netH = 2 * pad + 18 + 4 + netg, nw = Math.floor((inner - 12) / 2);
    const netHtml = card(0, 0, colw, netH, [['Download', '2.4 MB/s', down], ['Upload', '38 KB/s', up]].map(([n, v, d], i) => { const x = pad + i * (nw + 12);
      return t('label', x, pad + 9, nw, 13, 'soft', n) + t('rate', x, pad + 9, nw, 13, 'strong mono', v, 'text-align:right') + bars(d, x, pad + 22, nw, netg); }).join(''));
    const procs = [['firefox', '8.2%', '1.4 GB'], ['rio', '3.1%', '212 MB'], ['compositor', '1.7%', '96 MB'], ['Isolated Web Co', '1.2%', '640 MB'],
      ['mpd', '0.6%', '38 MB'], ['Telegram', '0.4%', '410 MB'], ['mpdgrid', '0.3%', '122 MB'], ['hub', '0.2%', '71 MB'], ['pipewire', '0.2%', '24 MB'],
      ['Xwayland', '0.1%', '88 MB'], ['iwd', '0.0%', '9 MB'], ['dbus-broker', '0.0%', '6 MB'], ['systemd', '0.0%', '14 MB'], ['wireplumber', '0.0%', '19 MB']];
    const sections = [
      { h: Math.round(time * 1.2 + Math.min(26, Math.max(15, Math.round(time * 0.14))) * 1.25), html: HUB.clock('14:07', 'Saturday, 12 December', time) },
      { h: chipsH, html: chipHtml }, { h: cpuH, html: cpuHtml }, { h: bothH, html: memHtml }, { h: netH, html: netHtml },
    ];
    const cols = two ? [sections.slice(0, 3), sections.slice(3)] : [sections];
    const out = cols.map((list, c) => {
      let y = 0, html = '';
      for (const s of list) {
        if (y + s.h > h) continue;
        html += `<div data-el="section" style="${at(0, y, colw, s.h)}">${s.html}</div>`;
        y += s.h + gap;
      }
      // The processes take what is left of the last column.
      const n = Math.min(procs.length, Math.floor((h - y - 2 * pad - 22) / proc));
      if (c === cols.length - 1 && n >= 3) {
        html += card(0, y, colw, 2 * pad + 22 + n * proc, t('name', pad, pad + 8, inner, 14, 'strong', 'Processes') + t('value', pad, pad + 8, inner, 12, 'weak mono', '412 tasks  up 3 d 4 h', 'text-align:right') +
          procs.slice(0, n).map(([p, cp, m], i) => { const y = pad + 22 + i * proc + proc / 2;
            return t('proc', pad, y, inner - 140, 13, 'soft', p) + t('cpu', pad, y, inner - 76, 12, 'weak mono', cp, 'text-align:right') + t('mem', pad, y, inner, 12, 'weak mono', m, 'text-align:right'); }).join(''));
      }
      return `<div style="${at(c * (colw + 16), 0, colw, h)}">${html}</div>`;
    }).join('');
    return `<div data-el="panel" style="position:relative;width:${w}px;height:${h}px">${out}</div>`;
  },
};
