{
draft({ id: 'pair-list', h: 140, title: 'Pair list (details, keybinds)', html:
  `<div class="label" data-el="caption">details</div><div class="pairs">` + [['title','Teardrop'],['artist','Massive Attack'],['year','1998'],['path','Massive Attack/Mezzanine (1998) [FLAC 24-96 remaster, deluxe edition]/01 - Angel.flac']].map(([k,v]) =>
  `<div class="row" data-el="row"><span class="lead" data-el="name">${k}</span><span class="text soft" data-el="value">${v}</span></div>`).join('') + `</div>` });
}
