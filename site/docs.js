'use strict';
const search = id('find');
const chapters = [...document.querySelectorAll('article')];
const entries = [], byHash = new Map();
const chooser = document.createElement('select');
chooser.setAttribute('aria-label','Choose a topic');
id('pick').append(chooser);
chooser.onchange = () => { location.hash = chooser.value; };

function link(text, hash) {
  const a = document.createElement('a');
  a.textContent = text;
  a.href = hash;
  return a;
}

for (const chapter of chapters) {
  const title = chapter.querySelector('h1').textContent;
  for (const section of chapter.querySelectorAll('section')) {
    const heading = section.querySelector('h2');
    const text = heading.textContent, hash = '#' + heading.id;
    const entry = {chapter, section, title, text, hash, command:section.dataset.command,
      words:(title+' '+section.textContent).toLowerCase()};
    if (!byHash.has('#'+chapter.id)) byHash.set('#'+chapter.id,entry);
    byHash.set(hash,entry);
    if (chapter.id==='html') byHash.set(hash.replace('#html-','#views-'),entry);
    entries.push(entry);
    for (const code of section.querySelectorAll('pre:not(.answer) code')) {
      const container=document.createElement('div'), copy=document.createElement('button');
      container.className='sample';
      code.id='example-'+heading.id+'-'+section.querySelectorAll('.sample').length;
      copy.dataset.copy=code.id;
      copy.textContent='Copy';
      copy.setAttribute('aria-label','Copy code');
      const pre=code.parentElement;
      pre.before(container);
      container.append(pre,copy);
    }
  }
}
byHash.set('#views-meters',byHash.get('#html-html-meters'));
const example = byHash.get('#start-knob-and-meter');
const meter = byHash.get('#views-meter');
example.section.append(link('Open the editor code',meter.hash));
meter.section.append(link('Open the processor code',example.hash));
for (const {section} of [example,meter]) {
  const player = link('Play Level ↗','Level.html');
  player.className='demo';
  player.target='_blank';
  player.rel='noopener';
  section.querySelector('.lookup').after(player);
}
// Link exact inline commands to their canonical answers.
const byCommand=new Map(entries.map(e=>[e.command.toLowerCase(),e]));
for (const code of document.querySelectorAll('article p code,article li code')) {
  const entry=byCommand.get(code.textContent.toLowerCase());
  if (entry && !code.closest('a')) code.replaceChildren(link(code.textContent,entry.hash));
}
function find() {
  const q=search.value.trim().toLowerCase();
  id('results').hidden=!q;
  id('chapters').hidden=!!q;
  if (!q) return;
  const terms=q.split(/[\s-]+/);
  const rank=e=> {
    const heading=e.text.toLowerCase();
    if (heading===q || e.command.toLowerCase()===q) return 5;
    if (heading.includes(q)) return 4;
    if (terms.every(t=>heading.includes(t))) return 3;
    if (e.words.includes(q)) return 2;
    return 1;
  };
  const hits=entries.filter(e=>terms.every(t=>e.words.includes(t)))
    .sort((a,b)=>rank(b)-rank(a));
  id('results').replaceChildren(...hits.map(e=>link(e.title+' / '+e.text,e.hash)));
  if (!hits.length) id('results').textContent='No matches. Try a command or parameter.';
}
function openPage() {
  const entry=byHash.get(location.hash) || entries[0];
  const {chapter,section,title,text,hash}=entry;
  for (const a of chapters) a.hidden=a!==chapter;
  const topics=entries.filter(e=>e.chapter===chapter);
  for (const e of topics) e.section.hidden=e.section!==section;
  for (const item of id('chapters').querySelectorAll('a')) {
    if (item.hash==='#'+chapter.id) {
      item.setAttribute('aria-current','page');
      if (innerWidth<751) id('chapters').scrollLeft=item.offsetLeft-28;
    } else item.removeAttribute('aria-current');
  }
  const list=id('topics').lastElementChild;
  list.replaceChildren(...topics.map(e=>{
    const item=link(e.text,e.hash);
    if(e===entry) item.setAttribute('aria-current','location');
    return item;
  }));
  const active=list.querySelector('[aria-current]');
  const panel=id('topics');
  if (active.offsetTop < panel.scrollTop || active.offsetTop + active.offsetHeight > panel.scrollTop + panel.clientHeight)
    panel.scrollTop=active.offsetTop-panel.clientHeight/2;
  chooser.replaceChildren(...topics.map(e=>new Option(e.text,e.hash)));
  chooser.value=hash;
  const step=entries.indexOf(entry);
  const prev=entries[step-1], next=entries[step+1];
  const turn = id('turn');
  turn.replaceChildren();
  if (prev) turn.append(link('← '+prev.text,prev.hash));
  if (next) {
    const a=link(next.text+' →',next.hash);
    a.className='next';
    turn.append(a);
  }
  document.title=text+' · '+title+' · MUD';
  scrollTo(0,0);
}
search.oninput=find;
id('results').onclick=e=>{
  const target=e.target.closest('a');
  if (!target) return;
  e.preventDefault();
  search.value='';find();search.blur();
  if (target.hash===location.hash) openPage();
  else location.hash=target.hash;
};
window.onhashchange=openPage;
document.addEventListener('keydown',e=>{
  if (e.key==='/' && document.activeElement!==search && !e.metaKey && !e.ctrlKey) {e.preventDefault();search.focus();}
  if (e.key==='Escape') {search.value='';find();search.blur();}
  if (e.key==='Enter' && document.activeElement===search && !id('results').hidden) id('results').querySelector('a')?.click();
});
openPage();
