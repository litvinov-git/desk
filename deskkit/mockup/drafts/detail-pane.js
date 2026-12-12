{
const rows = [['Artist','Massive Attack'],['Year','1991'],['Length','47:12'],['Added','2024-03-18'],['Path','Massive Attack/Mezzanine (1998) [FLAC 24-96 remas…']];
draft({ id: 'detail-pane', title: 'Detail pane (cover, actions, details)', html:
  `<div style="display:flex;gap:6px"><div class="cover" data-el="cover" style="width:388px;height:388px;flex:none"></div>
   <div style="flex:1;min-width:0"><div style="text-align:center;padding-top:6px"><div class="strong" data-el="title" style="font-size:16px;line-height:22px">Mezzanine</div><div class="weak" data-el="subtitle">Massive Attack</div></div>
   <div class="guide" data-el="line" style="height:28px"><span class="e" data-el="entry"><u>A</u>dd to</span><span class="e" data-el="entry"><u>Q</u>ueue</span><span class="e" data-el="entry"><u>N</u>ew</span></div>
   <div class="pairs">${rows.map(([k,v]) => `<div class="row" data-el="row"><span class="lead" data-el="name" style="width:104px">${k}</span><span class="text soft" data-el="value">${v}</span></div>`).join('')}</div></div></div>` });
}
