{
// egui draws the magnifier as shapes: a circle and a handle.
const mag = `<svg data-el="icon" width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="var(--secondary)" stroke-width="1"><circle cx="6" cy="6" r="4.5"/><line x1="9.3" y1="9.3" x2="12.5" y2="12.5"/></svg>`;
draft({ id: 'search-field', h: 60, title: 'Search field (inline, no box)', html:
  `<div data-el="field" style="height:36px;border-bottom:1px solid var(--text);display:flex;align-items:center;gap:8px;padding:0 2px">${mag}<span data-el="caret" style="width:1px;height:16px;background:var(--text)"></span></div>` });
}
