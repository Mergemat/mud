import {Data3DTexture,DynamicDrawUsage,Group,InstancedMesh,LinearFilter,Object3D,OrthographicCamera,RepeatWrapping,RGBAFormat,
  Scene,ShaderMaterial,SphereGeometry,Vector2,WebGLRenderer} from 'three'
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
    uniforms:{clay:{value:clay}, time:{value:0}, light:{value:new Vector2()}},
    vertexShader:`
      uniform highp sampler3D clay;
      uniform float time;
      varying vec3 p,n,v;
      void main(){
        p=position;
        vec3 q=position+normal*(texture(clay,p*.36).x-.5)*.009;
        float weight=smoothstep(.73,1.35,-p.y);
        q.y-=weight*weight*(.052+.075*sin(time*1.7+p.x*4.));
        q.y+=.012*sin(time*1.6+p.x*3.+p.y*1.8);
        // Inverse scale keeps highlights on the stretched droplet surfaces.
        mat3 m=mat3(instanceMatrix);
        vec3 scale2=vec3(dot(m[0],m[0]),dot(m[1],m[1]),dot(m[2],m[2]));
        vec4 eye=modelViewMatrix*(instanceMatrix*vec4(q,1.));
        n=normalize(normalMatrix*(m*(normal/scale2)));
        v=-eye.xyz;
        gl_Position=projectionMatrix*eye;
      }`,
    fragmentShader:`
      uniform highp sampler3D clay;
      uniform vec2 light;
      varying vec3 p,n,v;
      void main(){
        // Low frequency folds under a wet surface, with smaller grains in the pits.
        vec4 folds=texture(clay,p*.21);
        vec4 ridges=texture(clay,p*.65+.022*folds.xyz);
        vec4 grit=texture(clay,p*3.31+.027*ridges.xyz);
        float pores=smoothstep(.50,.84,grit.x+.14*ridges.y);
        vec3 N=normalize(n+.11*(folds.xyz-.5)+.048*(ridges.xyz-.5)+.028*(grit.xyz-.5));
        N.xy-=light*.044;
        N=normalize(N);
        vec3 R=reflect(-normalize(v),N);
        float rim=pow(1.-max(dot(normalize(v),N),0.),3.);
        float top=smoothstep(.26,1.,R.y);
        float strip=(1.-smoothstep(0.,.08,abs(R.y+.28*R.x-.54)-.085))*smoothstep(-.12,.37,-R.x);
        float panel=smoothstep(.82,.98,dot(R,normalize(vec3(-.84,.4,-.7))));
        float rimLight=smoothstep(.92,.995,dot(R,normalize(vec3(.95,.4,-.36))));
        float gloss=pow(max(0.,dot(R,normalize(vec3(-.68,.73,.38)))),72.);
        float depth=smoothstep(-.31,.32,p.z);
        // Warm bounce from the floor and the two long strips of the softbox.
        float kick=pow(max(0.,dot(R,normalize(vec3(.73,-.50,.48)))),18.);
        float rail=1.-smoothstep(.018,.11,abs(R.y+.4*R.x-.97));
        float sheen=pow(max(dot(R,normalize(vec3(-.32,.3,1.))),0.),12.);
        vec3 mud=vec3(.108,.059,.034)*(.75+folds.x*.48+grit.a*.15);
        mud+=vec3(.12,.059,.018)*kick+vec3(.145,.094,.068)*sheen;
        mud*=1.-.12*pores;
        mud+=vec3(.55,.44,.34)*rail*smoothstep(.3,.8,R.x);
        mud+=vec3(.105,.073,.046)*max(N.y+.18,0.);
        mud+=vec3(.14,.073,.014)*smoothstep(.15,.87,-N.y);
        mud+=vec3(1.,.954,.89)*(.82*strip+.78*panel+.22*top+.91*gloss+.67*rimLight+.10*rim);
        mud*=.66+.34*depth;
        gl_FragColor=vec4(mud,1.);
      }`
  })
  return {clay,material}
}

export function mount(canvas:HTMLCanvasElement, prepare:(word?:Group)=>void){
  const context=canvas.getContext('webgl2',{alpha:true,antialias:true})
  if(!context){canvas.dataset.fallback='true';prepare();return}
  const renderer=new WebGLRenderer({canvas,context,alpha:true,antialias:true})
  const scene=new Scene(), group=new Group()
  scene.add(group)
  const camera=new OrthographicCamera(-4.38,4.38,2.19,-2.19,.1,24)
  camera.position.z=10
  const {material,clay}=glaze()
  const letters=[0,1,2].map(i=>{
    // Use one shader program for the letters and the entire splash.
    const mesh=new InstancedMesh(letter(i),material,1)
    mesh.position.x=[-2.27,.16,2.41][i]
    mesh.rotation.z=[.025,-.035,.03][i]
    group.add(mesh)
    return mesh
  })
  // The inline title shares the meshes and glaze, without the flying drops.
  const word=group.clone()
  word.rotation.set(.12,-.05,.05)
  // Plump tips trail off into a narrow neck. Reuse one mesh for every
  // droplet, oriented along the tangent of its own ballistic arc.
  const bead=new SphereGeometry(1,16,12)
  const pos=bead.attributes.position
  for(let i=0;i<pos.count;i++){
    const y=pos.getY(i), taper=1+.24*y
    pos.setXYZ(i,pos.getX(i)*taper+.14*y*y,y,pos.getZ(i)*taper)
  }
  bead.computeVertexNormals()
  // Each group is a frozen splash with a few satellites. Space them around
  // the outside contours so even the smallest layouts keep open counters.
  const spray=[
    [-3.45,.77,-.51,.64,.105],[-3.58,.14,-.54,.27,.051],
    [-3.55,-.56,-.50,-.20,.094],[-3.39,-.95,-.32,-.42,.055],
    [-1.37,1.15,.43,.62,.078],[-2.87,1.20,-.26,.51,.047],
    [1.07,1.16,-.28,.65,.094],[2.24,1.23,.36,.52,.052],
    [3.02,1.02,.64,.66,.082],[3.42,.44,.59,.32,.063],
    [3.56,-.18,.51,-.22,.117],[3.48,-.83,.41,-.52,.065]
  ]
  const drops=spray.flatMap(([sx,sy,vx,vy,r],i)=>
    [1,.39,.18].map((size,j)=>({sx,sy,vx,vy,size:r*size,i,j})))
  const splash=new InstancedMesh(bead,material,drops.length)
  splash.instanceMatrix.setUsage(DynamicDrawUsage)
  splash.frustumCulled=false
  group.add(splash)
  const drop=new Object3D()
  let portrait=false
  let frame=0,visible=false,last=0,x=0,y=0
  let t=0,top=0,height=1
  const spread=[.61,1,.25]
  const light=material.uniforms.light.value
  const reduce=matchMedia('(prefers-reduced-motion: reduce)')
  function draw(now:number){
    frame=0
    if(!visible||document.hidden)return
    render(now)
    if(!reduce.matches)frame=requestAnimationFrame(draw)
  }
  function render(now:number){
    const dt=Math.min(.05,Math.max(0,(now-last)*.001))
    last=now
    if(reduce.matches)t=0
    else t+=dt
    const follow=reduce.matches?1:1-Math.exp(-7*dt)
    light.x+=((reduce.matches?0:x)-light.x)*follow
    light.y+=((reduce.matches?0:-y)-light.y)*follow
    const scroll=reduce.matches?0:Math.min(1,Math.max(0,(scrollY-top)/height))
    group.rotation.y+=((reduce.matches?0:x*.115)+Math.sin(t*.61)*.055-group.rotation.y)*follow
    group.rotation.x+=((reduce.matches?0:y*.06)+.105+.02*Math.sin(t*.93)+scroll*.17-group.rotation.x)*follow
    material.uniforms.time.value=t
    letters.forEach((m,i)=>{
      m.position.y=.032*Math.sin(t*1.42+i*2.3)-.018
      m.rotation.y=Math.sin(t*.78+i*2)*.065
    })
    drops.forEach(({sx,sy,vx,vy,size,i,j},index)=>{
      const phase=i*2.39+t*(.82+.12*(i%5))-j*.42
      const flight=spread[j]+.105*Math.sin(phase)
      const high=portrait && sy>1
      const reach=high?3.3:1
      const dy=vy*reach
      drop.position.set(sx+vx*flight*(high?1.45:1)+.043*Math.sin(phase*1.3),
        sy+dy*flight-.135*flight*flight+(high ? .43 : 0)+j*.044*Math.cos(i*2),
        .46*Math.cos(phase*.72+j))
      drop.rotation.z=Math.atan2(-vx,dy-.27*flight)+.10*Math.sin(phase)
      drop.rotation.x=.3*Math.sin(phase)
      const radius=size*(high?1.8:1)
      const stretch=1.45+.24*Math.sin(phase+.65)
      drop.scale.set(radius/Math.sqrt(stretch),radius*stretch,radius)
      drop.updateMatrix()
      splash.setMatrixAt(index,drop.matrix)
    })
    splash.instanceMatrix.needsUpdate=true

    renderer.render(scene,camera)
    if(!canvas.dataset.ready) canvas.dataset.ready='true'
    prepare(word)
  }
  function wake(){if(!frame)frame=requestAnimationFrame(draw)}
  function resize(){
    const w=canvas.clientWidth,h=canvas.clientHeight
    if(!w||!h)return
    top=canvas.getBoundingClientRect().top+scrollY
    height=h
    portrait=h>w
    group.rotation.z=portrait ? .095 : .015
    letters.forEach(m=>m.scale.y=portrait?1.2:1)
    // Resizing clears the framebuffer, even when the canvas is offscreen.
    // Populate it in the same paint cycle so a jump back never shows only
    // the shadow while the intersection observer is still catching up.
    renderer.setDrawingBufferSize(w,h,Math.min(2,devicePixelRatio,1850/w))
    camera.top=4.38*h/w
    camera.bottom=-camera.top
    camera.updateProjectionMatrix()
    render(performance.now())
  }
  const bounds=new ResizeObserver(resize)
  const observer=new IntersectionObserver(([entry])=>{
    visible=entry.isIntersecting
    if(!visible)prepare(word)
    wake()
  })
  function point(e:PointerEvent){
    x=Math.max(-1,Math.min(1,e.clientX/innerWidth*2-1))
    y=Math.max(-1,Math.min(1,e.clientY/innerHeight*2-1))
  }
  function reset(){x=0;y=0}
  bounds.observe(canvas)
  observer.observe(canvas)
  addEventListener('pointermove',point)
  document.documentElement.addEventListener('pointerleave',reset)
  canvas.addEventListener('webglcontextrestored',wake)
  document.addEventListener('visibilitychange',wake)
  reduce.addEventListener('change',wake)
  return ()=>{
    bounds.disconnect();observer.disconnect();cancelAnimationFrame(frame)
    removeEventListener('pointermove',point)
    document.documentElement.removeEventListener('pointerleave',reset)
    canvas.removeEventListener('webglcontextrestored',wake)
    document.removeEventListener('visibilitychange',wake)
    reduce.removeEventListener('change',wake)
    letters.forEach(m=>{m.dispose();m.geometry.dispose()})
    word.children.forEach(m=>{if(m instanceof InstancedMesh)m.dispose()})
    splash.dispose();bead.dispose();clay.dispose();material.dispose();renderer.dispose()
  }
}

const canvas = document.querySelector<HTMLCanvasElement>('.sculpture canvas')
if(canvas){
  // Let the hero paint before preparing the next section. A deep link
  // starts the studio immediately, even when the hero never enters view.
  let props:ReturnType<typeof studio>
  let pending=0
  const stop=mount(canvas,word=>{
    if(!pending)pending=requestAnimationFrame(()=>{props=studio(word)})
  })
  if(import.meta.hot)import.meta.hot.dispose(()=>{
    cancelAnimationFrame(pending)
    stop?.()
    props?.()
  })
}
