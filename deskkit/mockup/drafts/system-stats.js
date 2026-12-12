// CPU and RAM: a muted label, the value and a 2px bar that fills as much as the value. Then the battery's gauge.
draft({ id: 'system-stats', title: 'System stats (quiet)', h: 80,
  html: `<div style="display:flex;justify-content:center;margin-top:12px">${HUB.stats()}</div>` });
