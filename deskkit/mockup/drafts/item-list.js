{
const songs = [['Angel','3:10'],['Risingson','3:33'],['Teardrop','3:56'],['Inertia Creeps','4:19'],['Exchange','4:42'],['Dissolved Girl','5:05'],
  ['Man Next Door','5:28'],['Black Milk','5:51'],['Mezzanine (extended mix with a title too long for any sensible column, to see how it is cut)','6:14'],['Group Four','6:37']];
draft({ id: 'item-list', title: 'Item list (queue rows)', html: songs.map(([t, d], i) =>
  `<div class="row ${i === 2 ? 'fill-hover' : ''}" data-el="row"><span class="lead" data-el="number">${i + 1}</span><span class="text soft" data-el="title">${t}</span><span class="trail" data-el="time" style="width:${(0.64 * Math.max(5, d.length) * 13).toFixed(1)}px">${d}</span></div>`).join('') });
}
