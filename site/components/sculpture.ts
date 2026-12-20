import {Data3DTexture,Group,LinearFilter,Mesh,OrthographicCamera,RepeatWrapping,RGBAFormat,
  Scene,ShaderMaterial,SphereGeometry,WebGLRenderer} from 'three'
import {studio} from './studio'
import {letter} from './clay'

function glaze(){
  let seed=17
  const bytes=new Uint8Array(32*32*32*4)
  for(let i=0;i<bytes.length;i++)bytes[i]=(seed=Math.imul(1664525,seed)+1013904223|0)>>>24
  const clay=new Data3DTexture(bytes,32,32,32)
  clay.format=RGBAFormat
  clay.minFilter=clay.magFilter=LinearFilter
  clay.wrapS=clay.wrapT=clay.wrapR=RepeatWrapping
  clay.needsUpdate=true
  const material=new ShaderMaterial({
    uniforms:{clay:{value:clay}, time:{value:0}},
    vertexShader:`
      uniform highp sampler3D clay;
      uniform float time;
      varying vec3 p,n,v;
      void main(){
        p=position;
        vec3 q=position+normal*(texture(clay,p*.36).x-.5)*.01;
        q.y+=.012*sin(time*1.6+p.x*3.+p.y*1.8);
        vec4 eye=modelViewMatrix*vec4(q,1.);
        n=normalMatrix*normal;
        v=-eye.xyz;
        gl_Position=projectionMatrix*eye;
      }`,
    fragmentShader:`
      uniform highp sampler3D clay;
      varying vec3 p,n,v;
      void main(){
        // Low frequency folds under a wet surface, with smaller grains in the pits.
        vec4 folds=texture(clay,p*.21);
        vec4 ridges=texture(clay,p*.65+.022*folds.xyz);
        vec4 grit=texture(clay,p*3.31+.027*ridges.xyz);
        vec3 N=normalize(n+.145*(folds.xyz-.5)+.065*(ridges.xyz-.5)+.023*(grit.xyz-.5));
        vec3 R=reflect(-normalize(v),N);
        float rim=pow(1.-max(dot(normalize(v),N),0.),3.);
        float top=smoothstep(.26,1.,R.y);
        float strip=(1.-smoothstep(0.,.08,abs(R.y+.28*R.x-.54)-.085))*smoothstep(-.12,.37,-R.x);
        float panel=smoothstep(.82,.98,dot(R,normalize(vec3(-.84,.4,-.7))));
        float rimLight=smoothstep(.92,.995,dot(R,normalize(vec3(.95,.4,-.36))));
        float gloss=pow(max(0.,dot(R,normalize(vec3(-.68,.73,.38)))),72.);
        float depth=smoothstep(-.31,.32,p.z);
        vec3 mud=vec3(.068,.039,.024)*(.9+folds.x*.44+grit.a*.085);
        mud+=vec3(.105,.073,.046)*max(N.y+.18,0.);
        mud+=vec3(.14,.073,.014)*smoothstep(.15,.87,-N.y);
        mud+=vec3(1.,.954,.89)*(.70*strip+.73*panel+.24*top+.86*gloss+.63*rimLight+.16*rim);
        mud*=.66+.34*depth;
        gl_FragColor=vec4(mud,1.);
      }`
  })
  return {clay,material}
}

export function mount(canvas:HTMLCanvasElement, prepare:()=>void){
  const context=canvas.getContext('webgl2',{alpha:true,antialias:true})
  if(!context){canvas.dataset.fallback='true';prepare();return}
  const renderer=new WebGLRenderer({canvas,context,alpha:true,antialias:true})
  const scene=new Scene(), group=new Group()
  scene.add(group)
  const camera=new OrthographicCamera(-4.38,4.38,2.19,-2.19,.1,24)
  camera.position.z=10
  const {material,clay}=glaze()
  const letters=[0,1,2].map(i=>{
    const mesh=new Mesh(letter(i),material)
    mesh.position.x=[-2.27,.16,2.41][i]
    mesh.rotation.z=[.025,-.035,.03][i]
    group.add(mesh)
    return mesh
  })
  const bead=new SphereGeometry(1,18,14)
  // Splashes travel on short arcs around the letter shoulders. The
  // projection reserves room for their entire path, including yaw and pitch.
  const drops=Array.from({length:34},(_,i)=>{
    const side=i%2?1:-1
    const u=(i*.618033989)%1
    const base=i<21?3.32:(i%4<2?.98:1.32)
    const x=side*(base+.1+.64*u)
    const y=i<21?Math.sin(i*19.7)*1.38:1.4+.13*Math.sin(i*35)
    const r=.017+.086*Math.pow(.5+.5*Math.sin(71*i),3)
    const drop=new Mesh(bead,material)
    drop.position.set(x,y,.34*Math.sin(i*11))
    drop.scale.set(r,r*(1.3+.42*Math.cos(i)),r)
    drop.rotation.z=-side*(.67+Math.sin(i)*.61)
    group.add(drop)
    return {drop,x,y,r}
  })
  let portrait=false
  let frame=0,visible=false,last=0,x=0,y=0
  const reduce=matchMedia('(prefers-reduced-motion: reduce)')
  function draw(now:number){
    frame=0
    if(!visible||document.hidden)return
    if(!reduce.matches)frame=requestAnimationFrame(draw)
    if(last && now-last<15 && frame)return
    last=now
    const t=reduce.matches?0:now*.001
    const scroll=reduce.matches?0:Math.min(1,Math.max(0,-canvas.getBoundingClientRect().top/canvas.clientHeight))
    group.rotation.y+=((reduce.matches?0:x*.115)+Math.sin(t*.61)*.055-group.rotation.y)*.11
    group.rotation.x+=((reduce.matches?0:y*.06)+.105+.02*Math.sin(t*.93)+scroll*.17-group.rotation.x)*.11
    material.uniforms.time.value=t
    letters.forEach((m,i)=>{
      m.position.y=.032*Math.sin(t*1.42+i*2.3)-.018
      m.rotation.y=Math.sin(t*.78+i*2)*.065
    })
    drops.forEach(({drop,y},i)=>{
      const wave=Math.sin(i+t*1.44)
      if(portrait && i>=21){
        const u=(i-21)/12
        drop.position.x=-3.55+7.1*u+.16*Math.sin(i*29+t*.56)
        drop.position.y=1.94+1.8*Math.pow(Math.sin(i*29),2)+wave*.15
      }else drop.position.y=y+wave*.072
      drop.rotation.y=t*.37+i
    })

    renderer.render(scene,camera)
    if(!canvas.dataset.ready) canvas.dataset.ready='true'
    prepare()
  }
  function wake(){if(!frame)frame=requestAnimationFrame(draw)}
  function resize(){
    const w=canvas.clientWidth,h=canvas.clientHeight
    if(!w||!h)return
    portrait=h>w
    group.rotation.z=portrait?.095:0
    letters.forEach(m=>m.scale.y=portrait?1.2:1)
    drops.forEach(({drop,x,r},i)=>{
      drop.position.x=x
      const size=portrait && i>=21? .045+.17*Math.pow(.5+.5*Math.sin(23*i),2):r
      drop.scale.set(size,size*(1.3+.42*Math.cos(i)),size)
    })
    renderer.setPixelRatio(Math.min(2,devicePixelRatio,1750/w))
    renderer.setSize(w,h,false)
    camera.top=4.38*h/w
    camera.bottom=-camera.top
    camera.updateProjectionMatrix()
    wake()
  }
  const bounds=new ResizeObserver(resize)
  const observer=new IntersectionObserver(([entry])=>{
    visible=entry.isIntersecting
    if(!visible)prepare()
    wake()
  })
  function point(e:PointerEvent){
    x=Math.max(-1,Math.min(1,e.clientX/innerWidth*2-1))
    y=Math.max(-1,Math.min(1,e.clientY/innerHeight*2-1))
  }
  bounds.observe(canvas)
  observer.observe(canvas)
  addEventListener('pointermove',point)
  document.addEventListener('visibilitychange',wake)
  reduce.addEventListener('change',wake)
  return ()=>{
    bounds.disconnect();observer.disconnect();cancelAnimationFrame(frame)
    removeEventListener('pointermove',point)
    document.removeEventListener('visibilitychange',wake)
    reduce.removeEventListener('change',wake)
    letters.forEach(m=>m.geometry.dispose())
    bead.dispose();clay.dispose();material.dispose();renderer.dispose()
  }
}

const canvas = document.querySelector<HTMLCanvasElement>('.sculpture canvas')
if(canvas){
  // Let the hero paint before preparing the next section. A deep link
  // starts the studio immediately, even when the hero never enters view.
  let props:ReturnType<typeof studio>
  let pending=0
  const stop=mount(canvas,()=>{
    if(!pending)pending=requestAnimationFrame(()=>{props=studio()})
  })
  if(import.meta.hot)import.meta.hot.dispose(()=>{
    cancelAnimationFrame(pending)
    stop?.()
    props?.()
  })
}
