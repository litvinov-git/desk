// The hub's app search: a boxless field and the fuzzy results, each row an icon, the name and a description under it.
draft({ id: 'app-results', title: 'App search with results (icon, name, description)',
  html: `<div style="display:flex;justify-content:center">${HUB.search('', 6, 520)}</div>` });
