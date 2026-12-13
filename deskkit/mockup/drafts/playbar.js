{
// The icons are shapes in egui (paint_icon): h = 0.2 of the 28 pt button, a triangle and bars around its centre.
const h = 5.6, c = 14;
// Round buttons; play is filled, its icon in the window's colour.
const poly = (pts, fill) => `<polygon points="${pts.map(p => p.join(',')).join(' ')}" fill="${fill}"/>`;
const bar = (x, w, fill = 'var(--text)') => `<rect x="${x}" y="${c - h}" width="${w}" height="${2 * h}" fill="${fill}"/>`;
const tri = (tip, base, fill = 'var(--text)') => poly([[base, c - h], [tip, c], [base, c + h]], fill);
const icon = (name, body, ground = 'var(--surface)') =>
  `<svg data-el="${name}" width="28" height="28"><circle cx="${c}" cy="${c}" r="${c}" fill="${ground}"/>${body}</svg>`;
draft({ id: 'playbar', h: 62, title: 'Playbar (progress line is the top edge)', html:
  `<div data-el="progress-track" style="height:6px;background:var(--surface_active);flex:none"><div data-el="progress" style="width:31.3%;height:6px;background:var(--accent)"></div></div>
   <div data-el="bar" style="display:flex;align-items:center;padding:6px 8px;gap:8px">
     ${icon('prev', bar(c - h, h * 0.3) + tri(c - h * 0.6, c + h))}${icon('play', tri(c + h, c - h * 0.8, 'var(--window)'), 'var(--text)')}${icon('next', bar(c + h * 0.7, h * 0.3) + tri(c + h * 0.6, c - h))}
     <span data-el="name" style="margin-left:8px;padding:0 8px;flex:1">Teardrop — Massive Attack</span>
     <span class="weak" data-el="time">1:14 / 3:56</span></div>` });
}
