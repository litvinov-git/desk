// The drafting kit: tokens panel, theme.toml import/export, layout spec, and the draft registry.
const root = document.documentElement.style;
const DEFAULTS = {
  palette: { window:'#000000', panel:'#000000', surface:'#1d1b1f', surface_hover:'#2a282d', surface_active:'#312f33',
             outline:'#312f33', text:'#d6d5da', secondary:'#949297', accent:'#d6d5da', accent_hover:'#ffffff', on_accent:'#000000' },
  radius: 8, metrics: { line_h:28, gap:20, row:2, title:1.2 }, body: 13,
};
const SLIDERS = { radius:[0,16,1], line_h:[16,48,1], gap:[4,48,1], row:[1,3.5,0.05], title:[1,2,0.05] };
let S = structuredClone(DEFAULTS);
const DRAFTS = [];
/** Registers a draft: {id, title, html, w, h}. Its pixels are the gallery specimen's, so `compare.sh` can diff them. */
function draft(d) { DRAFTS.push(d); }
const Q = new URLSearchParams(location.search);

function apply() {
  for (const [k,v] of Object.entries(S.palette)) root.setProperty('--'+k, v);
  root.setProperty('--radius', S.radius+'px');
  for (const [k,v] of Object.entries(S.metrics)) root.setProperty('--'+k, v + (k==='line_h'||k==='gap' ? 'px' : ''));
  root.setProperty('--body', S.body+'px');
}
function build() {
  const pal = document.getElementById('palette'), met = document.getElementById('metrics'), dr = document.getElementById('draftonly');
  pal.innerHTML = met.innerHTML = dr.innerHTML = '';
  for (const k in S.palette) {
    const l = document.createElement('label'); l.innerHTML = `<span>${k}</span><input type=color value="${S.palette[k]}"><code>${S.palette[k]}</code>`;
    const i = l.querySelector('input'), c = l.querySelector('code');
    i.oninput = () => { S.palette[k] = i.value; c.textContent = i.value; apply(); };
    pal.append(l);
  }
  const slider = (host, label, get, set, [min,max,step]) => {
    const l = document.createElement('label'); l.innerHTML = `<span>${label}</span><input type=range min=${min} max=${max} step=${step} value="${get()}"><code>${get()}</code>`;
    const i = l.querySelector('input'), c = l.querySelector('code');
    i.oninput = () => { set(+i.value); c.textContent = i.value; apply(); };
    host.append(l);
  };
  slider(met, 'radius', () => S.radius, v => S.radius = v, SLIDERS.radius);
  for (const k in S.metrics) slider(met, k, () => S.metrics[k], v => S.metrics[k] = v, SLIDERS[k]);
  slider(dr, 'body size', () => S.body, v => S.body = v, [10,22,1]);
}
const f = n => +(+n).toFixed(3);
function toml() {
  const p = Object.entries(S.palette).map(([k,v]) => `${k} = "${v}"`).join('\n');
  const m = Object.entries(S.metrics).map(([k,v]) => `${k} = ${Number.isInteger(+v) ? v + '.0' : f(v)}`).join('\n');
  return `name = "desk"\nradius = ${S.radius}.0\n\n[palette]\n${p}\n\n[metrics]\n${m}\n`;
}
function parse(text) {
  let sec = '';
  for (const line of text.split('\n')) {
    const t = line.trim(); if (!t || t[0]==='#') continue;
    const h = t.match(/^\[(\w+)\]$/); if (h) { sec = h[1]; continue; }
    const m = t.match(/^(\w+)\s*=\s*"?([^"]+)"?$/); if (!m) continue;
    const [,k,v] = m;
    if (sec==='palette' && k in S.palette) S.palette[k] = v.startsWith('#') ? v : '#'+v;
    else if (sec==='metrics' && k in S.metrics) S.metrics[k] = +v;
    else if (!sec && k==='radius') S.radius = +v;
  }
}
const say = t => document.getElementById('msg').textContent = t;
const copy = async (text, ok) => { try { await navigator.clipboard.writeText(text); say(ok); } catch { prompt('Copy this:', text); } };

function spec(only) {
  const names = Object.fromEntries(Object.entries(S.palette).reverse().map(([k,v]) => [v.toLowerCase(), k]));  // first name wins
  const hex = c => '#' + c.match(/\d+/g).slice(0,3).map(n => (+n).toString(16).padStart(2,'0')).join('');
  const tok = c => c === 'rgba(0, 0, 0, 0)' ? null : (names[hex(c)] ?? hex(c));
  const out = { tokens: { radius:S.radius, metrics:S.metrics, body:S.body }, drafts:{} };
  document.querySelectorAll('.draft').forEach(d => {
    if (only && d.id !== 'd-' + only) return;
    const base = d.querySelector('.win').getBoundingClientRect(), list = [];
    d.querySelectorAll('[data-el]').forEach(e => {
      const r = e.getBoundingClientRect(), cs = getComputedStyle(e);
      const own = [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim());
      list.push({ el: e.dataset.el, x:f(r.left-base.left), y:f(r.top-base.top), w:f(r.width), h:f(r.height),
        font: own ? cs.fontSize + (cs.fontFamily.includes('Mono') ? ' mono' : '') : undefined, text: own ? tok(cs.color) : undefined,
        fill: tok(cs.backgroundColor), stroke: parseFloat(cs.borderTopWidth) ? tok(cs.borderTopColor) : undefined,
        pad: cs.padding !== '0px' ? cs.padding : undefined, gap: cs.columnGap !== 'normal' ? cs.columnGap : undefined });
    });
    out.drafts[d.id.slice(2)] = { size: [f(base.width), f(base.height)], parts: list };
  });
  return out;
}

function start() {
  const only = Q.get('only');
  document.body.className = only ? 'only' : 'tool';
  const stage = document.getElementById('stage');
  for (const d of DRAFTS) {
    if (only && d.id !== only) continue;
    const s = document.createElement('section'); s.className = 'draft'; s.id = 'd-' + d.id;
    s.innerHTML = (only ? '' : `<h2>${d.title}</h2>`) + `<div class="win" style="${d.w ? `width:${d.w}px;` : ''}${d.h ? `height:${d.h}px;` : ''}"><div class="page">${d.html}</div></div>`;
    stage.append(s);
  }
  if (only) { document.getElementById('tweak').remove(); document.getElementById('stage').style.cssText = 'padding:0;gap:0;overflow:hidden'; }
  else {
    build();
    document.getElementById('exp').onclick = () => copy(toml(), 'theme.toml copied: save it as ~/.config/desk/theme.toml');
    document.getElementById('imp').onclick = () => { const t = prompt('Paste theme.toml'); if (t) { parse(t); build(); apply(); say('imported'); } };
    document.getElementById('reset').onclick = () => { S = structuredClone(DEFAULTS); build(); apply(); say('reset'); };
    document.getElementById('spec').onclick = () => copy(JSON.stringify(spec(), null, 1), 'layout spec copied: paste it to the agent');
  }
  apply();
  window.__spec = spec;  // for scripts: compare.sh, tests
}
