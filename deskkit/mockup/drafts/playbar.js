{
// The icons are shapes in egui (paint_icon): h = 0.2 of the 28 pt button, a triangle and bars around its centre.
const h = 5.6, c = 14;
const poly = pts => `<polygon points="${pts.map(p => p.join(',')).join(' ')}" fill="var(--text)"/>`;
const bar = (x, w) => `<rect x="${x}" y="${c - h}" width="${w}" height="${2 * h}" fill="var(--text)"/>`;
const tri = (tip, base) => poly([[base, c - h], [tip, c], [base, c + h]]);
const icon = (name, body) => `<svg data-el="${name}" width="28" height="28">${body}</svg>`;
draft({ id: 'playbar', h: 62, title: 'Playbar (progress line is the top edge)', html:
  `<div data-el="progress-track" style="height:6px;background:var(--surface_active);flex:none"><div data-el="progress" style="width:31.3%;height:6px;background:var(--accent)"></div></div>
   <div data-el="bar" style="display:flex;align-items:center;padding:0 8px 2px;gap:8px;margin-top:-3px">
     ${icon('prev', bar(c - h, h * 0.3) + tri(c - h * 0.6, c + h))}${icon('play', tri(c + h, c - h * 0.8))}${icon('next', bar(c + h * 0.7, h * 0.3) + tri(c + h * 0.6, c - h))}
     <span data-el="name" style="margin-left:8px;padding:0 8px;flex:1">Teardrop — Massive Attack</span>
     <span class="mono weak" data-el="time">1:14 / 3:56</span></div>` });
}
