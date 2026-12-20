import {
  BufferAttribute, BufferGeometry, Data3DTexture, InstancedMesh, LinearFilter, RepeatWrapping, Vector2,
  CatmullRomCurve3, CylinderGeometry, Group, Mesh, OrthographicCamera, Scene,
  ShaderMaterial, TorusGeometry, TubeGeometry, Vector3, WebGLRenderer
} from 'three'
import type {ClayCanvas} from './clay'

type Point = [number,number,number]
type Finish = 'vinyl'|'steel'|'brass'|'saffron'|'signal'|'leather'
const finishes:Record<Finish,number[]> = {
  vinyl:[.105,.098,.095,.25], steel:[.62,.61,.59,1], brass:[.99,.72,.29,1],
  saffron:[1,.76,.025,.28],signal:[1,.255,.035,.3],leather:[.09,.086,.084,.15]
}

// One studio light rig, with long strip lights reflected in the jack barrels.
function finish(key:Finish){
  return new ShaderMaterial({
    uniforms:{surface:{value:finishes[key]},grain:{value:key==='leather'?.053:.012}},
    vertexShader:`
      varying vec3 N,P;
      void main(){
        P=position;
        N=normalMatrix*normal;
        gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);
      }`,
    fragmentShader:`
      varying vec3 N,P;
      uniform vec4 surface;
      uniform float grain;
      void main(){
        vec3 n=normalize(N);
        vec3 r=reflect(vec3(0.,0.,-1.),n);
        float rough=surface.w;
        // Fine compression folds around the earpad seam and a grazing highlight.
        float leather=1.-step(.2,rough);
        float angle=atan(P.y,P.x);
        float pleat=sin(93.*angle+.09*P.z+1.5*sin(32.*angle));
        float seam=exp(-abs(length(P.xy)-103.)*1.05);
        float ridges=sin(P.y*3.7)*step(.8,rough);
        float k=dot(normalize(vec3(-.36,.73,.56)),n);
        float f=pow(1.-clamp(n.z,0.,1.),3.);
        float band=r.y-.26*r.x;
        float key=smoothstep(.43,.67,band)*(1.-smoothstep(.75,.93,band));
        float rim=smoothstep(.6,.98,-r.x)*smoothstep(-.55,.4,r.y);
        float fill=1.-smoothstep(.02,.17,abs(band+.77));
        vec3 base=surface.rgb*(.45+.59*k+.09*n.z);
        vec3 color=base+vec3(.92,.95,1.)*rough*(key*.62+rim*.65+fill*.24+f*.7);
        if(rough>.8){
          float a=r.x*.47+r.y;
          float box=smoothstep(-.22,-.15,a)-smoothstep(.19,.22,a);
          float edge=smoothstep(.67,.69,a)-smoothstep(.75,.77,a);
          color=surface.rgb*(.45+.34*sin(a*6.)+.83*box+.9*edge+.79*key+.8*fill+f*.82);
          color+=vec3(.33)*pow(max(0.,key),4.);
          color*=.974+.026*ridges;
        }
        color+=leather*((.016*pleat+.066*seam)*smoothstep(60.,108.,length(P.xy))+.023*k);
        float noise=fract(52.982*fract(dot(gl_FragCoord.xy,vec2(.06711,.005837))))-.5;
        gl_FragColor=vec4(color+noise*grain,1.);
      }`
  })
}
function kit(){
  const materials=new Map<Finish,ShaderMaterial>()
  function part(parent:Group, geometry:CylinderGeometry|TorusGeometry|TubeGeometry, key:Finish){
    if(!materials.has(key))materials.set(key,finish(key))
    const mesh=new Mesh(geometry,materials.get(key))
    parent.add(mesh)
    return mesh
  }
  function tube(g:Group,points:Point[],r:number,key:Finish,segments=84){
    const curve=new CatmullRomCurve3(points.map(p=>new Vector3(...p)))
    return part(g,new TubeGeometry(curve,segments,r,20,false),key)
  }
  // Axial coordinates make the plug profile independent of its angle.
  function barrel(g:Group,from:number,to:number,r:number,tip:number,key:Finish){
    const mesh=part(g,new CylinderGeometry(tip,r,to-from,48),key)
    mesh.rotation.z=-Math.PI/2
    mesh.position.x=(from+to)/2
    return mesh
  }
  function lead(g:Group,points:Point[],key:Finish){
    tube(g,points,10,key,210)
    const root=new Group()
    const end=points.at(-1)!,prev=points.at(-2)!
    root.position.set(...end)
    root.rotation.z=Math.atan2(end[1]-prev[1],end[0]-prev[0])
    g.add(root)
    barrel(root,-3,37,12,16,'vinyl')
    for(let i=0;i<6;i++)barrel(root,1+i*5,4+i*5,13+i*.59,13+i*.59,'vinyl')
    barrel(root,34,39,16,19,'steel')
    barrel(root,39,98,19,19,'vinyl')
    for(let i=0;i<12;i++)barrel(root,45+i*2.7,46+i*2.7,19.6,19.6,'vinyl')
    barrel(root,85,92,19.25,19.25,key==='signal'?'signal':'saffron')
    barrel(root,98,103,19,17,'steel')
    barrel(root,103,110,17,17,'steel')
    barrel(root,110,112,17,12,'steel')
    barrel(root,112,162,8,8,'brass')
    for(const x of [140,159])barrel(root,x,x+3,8.2,8.2,'vinyl')
    barrel(root,162,169,8.1,5.8,'brass')
    barrel(root,169,176,6,8.3,'brass')
    barrel(root,176,182,8.3,3,'brass')
  }
  function headphones(g:Group){
    const arc:Point[]=Array.from({length:41},(_,i)=>{
      const a=i*Math.PI/40
      return [392*Math.cos(a),16+325*Math.sin(a),0]
    })
    tube(g,arc,23,'vinyl').scale.z=1.65
    tube(g,arc.slice(5,-5).map(([x,y])=>[x*.962,y-15,-10]),28,'leather').scale.z=1.45
    tube(g,arc.map(([x,y])=>[x,y+12,28]),3,'steel')
    for(const side of [-1,1]){
      const pivot=new Group()
      pivot.position.set(393*side,-86,0)
      g.add(pivot)
      pivot.rotation.z=side*.20
      pivot.rotation.y=side*.38
      pivot.scale.x=side
      tube(pivot,[[19,139,0],[24,86,0],[28,16,0],[10,0,0]],14,'steel')
      tube(pivot,[[19,149,0],[21,120,0],[22,102,0]],22,'vinyl')
      const cup=new Group()
      pivot.add(cup)
      cup.scale.y=1.24
      barrel(cup,-77,3,103,107,'vinyl')
      barrel(cup,-83,-73,104,104,'steel')
      barrel(cup,-76,-71,105,105,'saffron')
      barrel(cup,2,9,107,103,'steel')
      barrel(cup,8,32,104,98,'vinyl')
      barrel(cup,31,45,98,72,'vinyl')
      barrel(cup,44,49,72,59,'steel')
      for(const x of [-69,-65,-61,21,25]){
        barrel(cup,x,x+1.8,x<0?104:102,x<0?104:102,'vinyl')
      }
      const pad=part(cup,new TorusGeometry(75,34,28,96),'leather')
      pad.position.x=-107
      pad.rotation.y=Math.PI/2
      const inner=barrel(cup,-99,-77,48,48,'vinyl')
      inner.scale.x=.96
      const badge=barrel(cup,0,10,26,25,'steel')
      badge.rotation.z=0
      badge.rotation.x=Math.PI/2
      badge.position.set(-21,0,109)
      const pin=badge.clone()
      pin.material=materials.get('vinyl')!
      pin.position.z+=3
      pin.scale.setScalar(.82)
      cup.add(pin)
      for(let i=0;i<3;i++){
        const stripe=barrel(cup,-31,-10,1.5,1.5,'saffron')
        stripe.position.set(-21,i*5-5,118)
        stripe.rotation.z+=.28
      }
    }
    const cord=new Group()
    cord.position.set(-406,-183,0)
    cord.scale.setScalar(.66)
    g.add(cord)
    lead(cord,[[0,0,0],[-4,-149,2],[91,-227,3],[236,-217,5],[328,-160,7],[445,-147,7]],'vinyl')
  }
  function assemble(kind:string,halfHeight:number){
    const g=new Group()
    if(kind==='leads'){
      lead(g,[[-810,73,3],[-543,50,4],[-452,-22,10],[-463,-75,14],[-516,-71,17],[-524,-20,22],[-456,48,30],[-399,55,30]],'vinyl')
      lead(g,[[790,-51,-6],[526,-65,-4],[468,4,2],[488,69,6],[550,64,11],[552,4,15],[486,-33,24],[406,-46,24]],'signal')
    }else if(kind==='coils'){
      for(const sign of [-1,1]){
        const span=Math.max(450,halfHeight+70)
        const turns=Math.ceil(span/36)
        const pts:Point[]=Array.from({length:turns*24+1},(_,i)=>{
          const a=i/(turns*24), u=a*2*turns*Math.PI
          return [sign*(550+65*Math.cos(u)+105*Math.sin(a*6+1)),span*(1-2*a)+38*Math.sin(u),65*Math.sin(u)]
        })
        tube(g,pts,11,sign===1?'signal':'saffron',turns*72)
      }
    }else headphones(g)
    return g
  }
  return {assemble,materials}
}

// Render directly into each visible canvas. Copying from a shared WebGL
// buffer forces the main thread to wait for the GPU, including the hero.
function studio(){
  let word:Group|undefined
  const targets=document.querySelectorAll<HTMLCanvasElement>('canvas[data-prop]')
  const renderers=new Map<HTMLCanvasElement,WebGLRenderer>()
  const {assemble,materials}=kit()
  function paint(c:HTMLCanvasElement){
    const w=Math.min(2200,Math.round(c.clientWidth*Math.min(devicePixelRatio,2)))
    if(!w)return
    const h=Math.round(w*c.clientHeight/c.clientWidth)
    let gl=renderers.get(c)
    if(!gl){
      const context=c.getContext('webgl2',{alpha:true,antialias:true})
      if(!context)return
      gl=new WebGLRenderer({canvas:c,context,alpha:true,antialias:true})
      renderers.set(c,gl)
      c.addEventListener('webglcontextrestored',restore)
    }else if(c.width===w && c.height===h && c.dataset.ready)return
    const x=600,y=x*h/w
    const camera=new OrthographicCamera(-x,x,y,-y,1,2000)
    camera.position.z=900
    const scene=new Scene(), object=assemble(c.dataset.prop!,y)
    scene.add(object)
    // Align the lettering with the live text baseline. Draw it into the
    // existing cable scene, with no additional canvas or animation loop.
    if(c.dataset.prop==='leads')word??=lettering()
    if(word && c.dataset.prop==='leads'){
      const slot=c.parentElement!.querySelector('.mud-type')!.getBoundingClientRect()
      const rect=c.getBoundingClientRect()
      const units=2*x/rect.width
      word.position.set((slot.left+slot.width/2-rect.left)*units-x,
        y-(slot.top+slot.height*.53-rect.top)*units,0)
      word.scale.setScalar(slot.width*units/6.97)
      scene.add(word)
      c.dataset.lettering='true'
    }
    gl.setSize(w,h,false)
    gl.render(scene,camera)
    c.dataset.ready='true'
    object.traverse(o=>{if(o instanceof Mesh)o.geometry.dispose()})
  }
  function restore(event:Event){
    const canvas=event.target as HTMLCanvasElement
    delete canvas.dataset.ready
    paint(canvas)
  }
  const resize=new ResizeObserver(entries=>entries.forEach(e=>paint(e.target as HTMLCanvasElement)))
  const observer=new IntersectionObserver(entries=>entries.forEach(e=>{
    if(e.isIntersecting)resize.observe(e.target)
    else resize.unobserve(e.target)
  }),{rootMargin:'360px'})
  targets.forEach(t=>observer.observe(t))
  return ()=>{
    observer.disconnect();resize.disconnect()
    materials.forEach(m=>m.dispose())
    renderers.forEach((gl,c)=>{
      c.removeEventListener('webglcontextrestored',restore)
      gl.dispose()
    })
  }
}

function lettering(){
  const model=document.querySelector<ClayCanvas>('.sculpture canvas')?.model
  if(!model)return
  const clay=new Data3DTexture(model.bytes,32,32,32)
  clay.minFilter=clay.magFilter=LinearFilter
  clay.wrapS=clay.wrapT=clay.wrapR=RepeatWrapping
  clay.needsUpdate=true
  const material=new ShaderMaterial({
    uniforms:{clay:{value:clay},time:{value:0},light:{value:new Vector2()}},
    vertexShader:model.vertexShader,fragmentShader:model.fragmentShader
  })
  const group=new Group()
  group.rotation.set(.12,-.05,.05)
  for(const {position,normal,index,x,z} of model.letters){
    const geometry=new BufferGeometry()
    geometry.setAttribute('position',new BufferAttribute(position,3))
    geometry.setAttribute('normal',new BufferAttribute(normal,3))
    geometry.setIndex(new BufferAttribute(index,1))
    const mesh=new InstancedMesh(geometry,material,1)
    mesh.position.x=x
    mesh.rotation.z=z
    group.add(mesh)
  }
  return group
}

const stop=studio()
if(import.meta.hot)import.meta.hot.dispose(stop)
