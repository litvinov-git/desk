{
const e = (name, cls = '') => `<span class="e ${cls}" data-el="entry"><u>${name[0]}</u>${name.slice(1)}</span>`;
const line = (names, cur) => `<div class="guide" data-el="line">${names.map(n => e(n, cur === undefined ? '' : n === cur ? 'cur' : 'dim')).join('')}</div>`;
// A key that is not the name's first letter (a playlist's digit) is written before the name, underlined.
const num = (k, n) => `<span class="e" data-el="entry"><u>${k}</u> ${n}</span>`;
const gap = '<div style="height:12px"></div>';   // the specimen's own space between groups
const wrap = ['Artist','Title','Year','New','Random','Invert','Length','Played','Added','Genre','Composer'];
draft({ id: 'key-guide', h: 215, title: 'Key guide (sort list, options actions)', html:
  `<div class="label" data-el="caption">a choice</div>${line(['Artist','Title','Year','New','Random','Invert'], 'Artist')}` + gap +
  `<div class="label" data-el="caption">actions</div><div class="guide" data-el="line">${e('Add to playlist')}${e('Queue')}${e('New playlist')}${num(1,'Night drives')}${num(2,'Jazz')}${num(3,'Concentration')}</div>` + gap +
  `<div class="label" data-el="caption">many entries wrap</div>${line(wrap, '')}` });
}
