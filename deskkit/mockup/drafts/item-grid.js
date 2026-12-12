{
// grid.rs: columns = floor((w + gap) / (180 + gap)), side = floor((w - 2 - gap*(cols-1)) / cols); a cell is the picture, 6 of air,
// the name and the sub line (16 each), `side + 43` high; rows are `gap` (8) apart.
const albums = [['Amber','Aphex Twin · 2002'],['Dummy (Deluxe)','Aphex Twin · 2011'],['Geogaddi','Aphex Twin · 2004'],['Mezzanine','Aphex Twin · 2018']];
window.gridTiles = (side, count, names = albums) => Array.from({ length: count }, (_, i) => names[i % names.length]).map(([n, s]) =>
  `<div data-el="tile" style="height:${side + 43}px"><div class="cover" data-el="cover" style="width:${side}px;height:${side}px"></div><div style="height:6px"></div>
   <div class="strong" data-el="name" style="height:16px;line-height:16px">${n}</div><div class="weak" data-el="sub" style="height:16px;line-height:16px">${s}</div></div>`).join('');
draft({ id: 'item-grid', title: 'Item grid (tiles fill the width, min 180)', html:
  `<div style="display:grid;grid-template-columns:repeat(4,210px);column-gap:8px;row-gap:8px">${gridTiles(210, 8)}</div>` });
}
