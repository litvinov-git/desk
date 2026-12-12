// Arrangement 2: two columns. The left one is the glance (clock, stats at its foot), the right one the search.
draft({ id: 'hub-split', h: 420, title: 'Hub, split',
  html: `<div style="position:relative;flex:1"><div style="position:absolute;left:24px;top:40px">${HUB.clock('14:07', 'Saturday, 12 December', 'start')}</div>
<div style="position:absolute;left:24px;bottom:4px">${HUB.stats()}</div>
<div style="position:absolute;right:24px;top:40px">${HUB.search('', 6, 400)}</div></div>` });
