'use strict';
const chapters = [...document.querySelectorAll('article')], search = id('find');
const entries = [];
for (const a of chapters) {
  const title = a.querySelector('h1').textContent;
  for (const el of a.querySelectorAll('h1,h2')) {
    const text = el.textContent;
    let words = title+' '+text;
    for (let n=el.nextElementSibling; n && !n.matches('h1,h2'); n=n.nextElementSibling) words+=' '+n.textContent;
    entries.push({text, hash:'#'+(el.id || a.id), title, words:words.toLowerCase(), a});
  }
}
function links(dest, rows, full) {
  dest.replaceChildren(...rows.map(({text,title,hash}) => {
    const a=document.createElement('a');
    a.textContent=full && text!==title ? title+' / '+text : text;
    a.href=hash;
    return a;
  }));
}
function find() {
  const q=search.value.trim().toLowerCase();
  id('results').hidden=!q;
  id('chapters').hidden=!!q;
  if (!q) return;
  const hits=entries.filter(e=>e.words.includes(q)).sort((a,b)=>Number(b.text.toLowerCase().includes(q))-Number(a.text.toLowerCase().includes(q)));
  links(id('results'),hits,true);
  if (!hits.length) id('results').textContent='No results. Try a command or parameter.';
}
function openPage() {
  const dest=id(location.hash.slice(1));
  const active=dest?.closest('article') || chapters[0];
  for (const a of chapters) a.hidden=a!==active;
  for (const link of id('chapters').querySelectorAll('a')) {
    if (link.hash==='#'+active.id) {
      link.setAttribute('aria-current','page');
      if (innerWidth<751) id('chapters').scrollLeft=link.offsetLeft-36;
    } else link.removeAttribute('aria-current');
  }
  links(id('topics').lastChild, entries.filter(e=>e.a===active && e.hash!=='#'+active.id),false);
  document.title=active.querySelector('h1').textContent+' · MUD';
  if (dest?.matches('h2')) dest.scrollIntoView();
  else scrollTo(0,0);
}
search.oninput=find;
id('results').onclick=e=>{
  const link=e.target.closest('a');
  if (!link) return;
  e.preventDefault();
  search.value='';find();search.blur();
  if (link.hash===location.hash) openPage();
  else location.hash=link.hash;
};
window.onhashchange=openPage;
document.addEventListener('keydown',e=>{
  if (e.key==='/' && document.activeElement!==search && !e.metaKey && !e.ctrlKey) {e.preventDefault();search.focus();}
  if (e.key==='Escape') {search.value='';find();search.blur();}
});
openPage();
