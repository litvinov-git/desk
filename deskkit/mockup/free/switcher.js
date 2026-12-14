// The switches of a preview page (the design-drafts skill). Two kinds of page:
//   switcher({ groups: [{ key: 'g', name: 'Ground', options: [['', 'Black'], ['charcoal', 'Charcoal']] }] })
//     variants of one design: a letter takes a group, a number picks its option (g2). The option's class goes on <body>.
//   switcher({ designs: [['ridges.html', 'Ridges'], ['clay.html', 'Clay']] })
//     completely different designs, each a page of its own shown in a frame: a number alone picks one.
// h hides the panel. The choice is kept in the address after '#'. Keys are read by their position (any layout).
function switcher({ groups, designs }) {
  if (groups?.some(g => g.key === 'h')) throw new Error('h is the key that hides the panel');
  const lists = designs
    ? [{ name: 'Design', options: designs }]
    : groups;
  const at = lists.map(() => 0);
  let held = 0;

  const style = document.createElement('style');
  style.textContent = `
    #switches { position:fixed; right:16px; bottom:16px; z-index:9; background:#1d1b1f; color:#d6d5da; border:1px solid #3f3e42; border-radius:8px; padding:8px 10px; font:12px Inter,system-ui,sans-serif; }
    #switches[hidden] { display:none; }
    #switches div { display:flex; gap:4px; align-items:center; margin:3px 0; }
    #switches label { width:80px; color:#949297; } #switches div.held label { color:#d6d5da; font-weight:600; }
    #switches u { text-underline-offset:3px; }
    #switches button { font:inherit; color:#949297; background:none; border:1px solid transparent; border-radius:6px; padding:3px 9px; cursor:pointer; }
    #switches button.on { background:#d6d5da; color:#000; font-weight:600; }
    #design { position:fixed; inset:0; width:100%; height:100%; border:0; pointer-events:none; }`;
  document.head.append(style);

  // The frame takes no pointer, so that the keys stay with this page.
  const frame = designs && document.body.appendChild(Object.assign(document.createElement('iframe'), { id: 'design', tabIndex: -1 }));
  const panel = document.body.appendChild(Object.assign(document.createElement('div'), { id: 'switches' }));

  const rows = lists.map((list, g) => {
    const row = panel.appendChild(document.createElement('div'));
    const label = row.appendChild(document.createElement('label'));
    label.innerHTML = list.key ? list.name.replace(new RegExp(list.key, 'i'), m => `<u>${m}</u>`) : list.name;
    list.options.forEach(([, text], i) => {
      const button = row.appendChild(document.createElement('button'));
      button.textContent = `${i + 1} ${text}`;
      button.onclick = () => { held = g; pick(g, i); button.blur(); };
    });
    return row;
  });

  function pick(g, i) {
    if (!lists[g].options[i]) return;
    if (at[g] !== i || (frame && !frame.getAttribute('src'))) {
      if (frame) frame.src = lists[g].options[i][0];
    }
    at[g] = i;
    if (!frame) lists.forEach((list, k) => list.options.forEach(([name], o) => name && document.body.classList.toggle(name, o === at[k])));
    show();
    history.replaceState(null, '', '#' + at.map(n => n + 1).join('-'));
  }
  function show() {
    rows.forEach((row, g) => {
      row.classList.toggle('held', !designs && g === held);
      row.querySelectorAll('button').forEach((b, i) => b.classList.toggle('on', i === at[g]));
    });
  }

  addEventListener('keydown', e => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const digit = /^(?:Digit|Numpad)(\d)$/.exec(e.code);
    if (digit) return pick(held, (+digit[1] || 10) - 1);
    const key = e.code.replace('Key', '').toLowerCase();
    if (key === 'h') panel.hidden = !panel.hidden;
    const g = lists.findIndex(list => list.key === key);
    if (g >= 0) { held = g; show(); }
  });

  const start = location.hash.slice(1).split('-');
  lists.forEach((list, g) => pick(g, list.options[start[g] - 1] ? start[g] - 1 : 0));
}
