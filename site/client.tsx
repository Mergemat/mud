import {studio} from './components/studio'

// React emits the complete page at build time. Attach controls as each
// section arrives so even a slow final chunk can't delay earlier sections.
function terminal(button:HTMLButtonElement){
  const status=button.querySelector('span')!
  const code=button.querySelector('code')!
  let timeout=0
  button.onclick=async()=>{
    try{
      await navigator.clipboard.writeText(code.textContent!)
      status.textContent='Copied'
    }catch{
      const range=document.createRange()
      range.selectNodeContents(code)
      const selection=getSelection()!
      selection.removeAllRanges()
      selection.addRange(range)
      if(document.execCommand('copy')){
        selection.removeAllRanges()
        status.textContent='Copied'
      }else status.textContent='Selected'
    }
    clearTimeout(timeout)
    timeout=window.setTimeout(()=>status.textContent='',1700)
  }
}

// Only promote a decoded frame. A stalled or failed fetch leaves the
// embedded native capture intact, including inside the enlarged preview.
async function enhance(el:HTMLElement,url:string){
  const img=new Image()
  img.alt=''
  img.decoding='async'
  img.fetchPriority='low'
  img.src=url
  try{await img.decode()}catch{return}
  if(el.isConnected)el.replaceChildren(img)
}

function capture(link:HTMLAnchorElement){
  const name=link.dataset.name!
  const poster=link.querySelector<HTMLElement>('.poster')!
  const video=link.querySelector('video')!
  const motion=matchMedia('(prefers-reduced-motion: reduce)')
  let inside=false,timer=0,frame=0
  function stop(){
    clearTimeout(timer)
    if(frame)video.cancelVideoFrameCallback(frame)
    frame=0
    video.hidden=true
    video.pause()
  }
  function update(){
    stop()
    if(!inside||motion.matches||document.hidden)return
    timer=window.setTimeout(()=>{
      if(!video.hasAttribute('src'))video.src=name+'.mp4'
      video.muted=true
      video.play().catch(stop)
    },video.readyState>=2?0:80)
  }
  video.onplaying=()=>{
    if(!inside||video.paused)return
    const show=()=>{if(inside&&!video.paused)video.hidden=false}
    if(video.requestVideoFrameCallback)frame=video.requestVideoFrameCallback(show)
    else show()
  }
  link.onpointerenter=e=>{
    if(e.pointerType==='touch'||e.buttons)return
    inside=true
    update()
  }
  link.onpointerleave=link.onpointercancel=()=>{inside=false;stop()}
  motion.addEventListener('change',update)
  document.addEventListener('visibilitychange',update)
  link.onclick=e=>{
    if(e.metaKey||e.ctrlKey||e.shiftKey||e.altKey)return
    e.preventDefault()
    inside=false
    stop()
    const template=link.parentElement!.querySelector('template')!
    const dialog=template.content.firstElementChild!.cloneNode(true) as HTMLDialogElement
    const preview=poster.cloneNode(true) as HTMLElement
    dialog.querySelector('.enlargement')!.append(preview)
    document.body.append(dialog)
    dialog.onclose=()=>dialog.remove()
    dialog.onclick=event=>{if(event.target===dialog)dialog.close()}
    dialog.querySelector('button')!.onclick=()=>dialog.close()
    dialog.showModal()
    void enhance(preview,link.href)
  }
}

function meters(lab:HTMLElement){
  const buttons=lab.querySelectorAll('button')
  const panels=lab.querySelectorAll<HTMLElement>('.reading')
  buttons.forEach((button,index)=>button.onclick=()=>{
    buttons.forEach((b,i)=>b.setAttribute('aria-pressed',String(index===i)))
    panels.forEach((p,i)=>p.hidden=index!==i)
  })
  const near=new IntersectionObserver(([entry])=>{
    if(!entry.isIntersecting)return
    near.disconnect()
    const atlas=new Image()
    atlas.fetchPriority='low'
    atlas.src='meters.webp'
    atlas.decode().then(()=>lab.classList.add('sharp')).catch(()=>{})
  },{rootMargin:Math.min(720,innerWidth*.85)+'px 0px'})
  near.observe(lab)
}

const wired=new WeakSet<Element>()
let stop:ReturnType<typeof studio>|undefined
function wire(){
  for(const button of document.querySelectorAll<HTMLButtonElement>('.terminal')){
    if(!wired.has(button)&&button.querySelector('span')){terminal(button);wired.add(button)}
  }
  for(const link of document.querySelectorAll<HTMLAnchorElement>('.capture')){
    if(!wired.has(link)&&link.parentElement?.querySelector('template')){
      capture(link)
      const poster=link.querySelector<HTMLElement>('.poster')!
      if(poster.clientWidth*devicePixelRatio>480)void enhance(poster,link.dataset.name+'-900.webp')
      wired.add(link)
    }
  }
  const lab=document.querySelector<HTMLElement>('#meters')
  if(lab&&!wired.has(lab)&&document.querySelector('#install')){meters(lab);wired.add(lab)}
  if(!stop&&document.querySelector('.mud-type canvas')){
    stop=studio(JSON.parse(document.getElementById('scene')!.textContent!))
  }
  if(document.querySelector('#install .terminal span'))observer.disconnect()
}
const observer=new MutationObserver(wire)
observer.observe(document,{subtree:true,childList:true})
wire()
if(import.meta.hot)import.meta.hot.dispose(()=>{observer.disconnect();stop?.()})
