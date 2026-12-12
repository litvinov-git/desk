{
const songs = [['Angel','3:10'],['Risingson','3:33'],['Teardrop','3:56'],['Inertia Creeps','4:19'],['Exchange','4:42'],['Dissolved Girl','5:05'],
  ['Man Next Door','5:28'],['Black Milk','5:51'],['Mezzanine (extended mix with a title too long for any sensible column, to see how it is cut)','6:14'],['Group Four','6:37']];
// layout.rs: the pages have a margin of 15; the side panel is as wide as its cover needs (here cover 210 + the songs beside it).
draft({ id: 'split-layout', title: 'Split layout (cover + songs left, grid right)', html:
  `<div style="display:flex;padding:15px 15px 0 15px;gap:0"><div data-el="cover" class="cover" style="width:210px;height:210px;flex:none"></div>
   <div data-el="songs" style="width:195px;margin-left:14px;flex:none"><div style="text-align:center;padding-top:6px"><div class="strong" data-el="title" style="font-size:16px;line-height:22px">Mezzanine</div><div class="weak" data-el="subtitle">Massive Attack</div></div>
   <div style="height:20px"></div>
   ${songs.map(([t, d], i) => `<div class="row ${i === 2 ? 'fill-hover' : ''}" data-el="row"><span class="lead" data-el="number">${i + 1}</span><span class="text soft" data-el="title">${t}</span><span class="trail" data-el="time" style="width:${(0.64 * Math.max(5, d.length) * 13).toFixed(1)}px">${d}</span></div>`).join('')}</div>
   <div data-el="grid" style="margin-left:15px;display:grid;grid-template-columns:repeat(2,198px);column-gap:8px;row-gap:8px">${gridTiles(198, 4)}</div></div>` });
}
