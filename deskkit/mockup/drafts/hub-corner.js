// Arrangement 3: the clock in the corner like a lock screen's, the search on the centre line, the stats in the other corner.
draft({ id: 'hub-corner', h: 420, title: 'Hub, corner clock',
  html: `<div style="position:relative;flex:1"><div style="position:absolute;left:24px;top:8px">${HUB.clock('14:07', 'Saturday, 12 December', 'start')}</div>
<div style="position:absolute;left:50%;margin-left:-220px;top:150px">${HUB.search('', 6, 440)}</div>
<div style="position:absolute;right:24px;bottom:4px">${HUB.stats()}</div></div>` });
