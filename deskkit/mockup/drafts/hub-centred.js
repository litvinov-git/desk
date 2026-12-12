// Arrangement 1: everything on the centre line: the clock on top, the search below it, the stats at the bottom.
draft({ id: 'hub-centred', h: 420, title: 'Hub, centred',
  html: `<div style="position:relative;flex:1"><div style="position:absolute;left:0;right:0;top:12px;display:flex;justify-content:center">${HUB.clock()}</div>
<div style="position:absolute;left:50%;margin-left:-240px;top:170px">${HUB.search('', 3, 480)}</div>
<div style="position:absolute;left:0;right:0;bottom:4px;display:flex;justify-content:center">${HUB.stats()}</div></div>` });
