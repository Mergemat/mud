import {clayModel,droplet,type ClayCanvas} from './clay'

// One program, one texture and four draws. Keep the first screen independent
// of the studio bundle, including when it is served over a cold connection.
function createRenderer(gl:WebGL2RenderingContext, model:ReturnType<typeof clayModel>, count:number){
  const program=gl.createProgram()!
  const shaders=[model.vertexShader,model.fragmentShader].map((source,i)=>{
    const shader=gl.createShader(i?gl.FRAGMENT_SHADER:gl.VERTEX_SHADER)!
    const header=i?`#define varying in
      out vec4 color;
      #define gl_FragColor color`:`#define varying out
      layout(location=0) in vec3 position;
      layout(location=1) in vec3 normal;
      layout(location=2) in mat4 instanceMatrix;
      uniform mat4 modelViewMatrix, projectionMatrix;
      #define normalMatrix mat3(modelViewMatrix)`
    gl.shaderSource(shader,'#version 300 es\nprecision highp float;\n'+header+'\n'+source)
    gl.compileShader(shader)
    gl.attachShader(program,shader)
    return shader
  })
  gl.linkProgram(program)
  shaders.forEach(s=>gl.deleteShader(s))
  const texture=gl.createTexture()
  gl.bindTexture(gl.TEXTURE_3D,texture)
  gl.texParameteri(gl.TEXTURE_3D,gl.TEXTURE_MIN_FILTER,gl.LINEAR)
  gl.texImage3D(gl.TEXTURE_3D,0,gl.RGBA8,32,32,32,0,gl.RGBA,gl.UNSIGNED_BYTE,model.bytes)
  const buffers:WebGLBuffer[]=[], arrays:WebGLVertexArrayObject[]=[]
  function buffer(target:number,data:Float32Array<ArrayBuffer>|Uint16Array<ArrayBuffer>,dynamic=false){
    const b=gl.createBuffer()!
    buffers.push(b)
    gl.bindBuffer(target,b)
    gl.bufferData(target,data,dynamic?gl.DYNAMIC_DRAW:gl.STATIC_DRAW)
    return b
  }
  function batch(mesh:ReturnType<typeof droplet>,instances=1){
    const vao=gl.createVertexArray()!
    arrays.push(vao)
    gl.bindVertexArray(vao)
    buffer(gl.ELEMENT_ARRAY_BUFFER,mesh.index)
    ;[mesh.position,mesh.normal].forEach((data,i)=>{
      buffer(gl.ARRAY_BUFFER,data)
      gl.enableVertexAttribArray(i)
      gl.vertexAttribPointer(i,3,gl.FLOAT,false,0,0)
    })
    const matrices=new Float32Array(instances*16)
    const transforms=buffer(gl.ARRAY_BUFFER,matrices,true)
    for(let j=0;j<4;j++){
      gl.enableVertexAttribArray(2+j)
      gl.vertexAttribPointer(2+j,4,gl.FLOAT,false,64,16*j)
      gl.vertexAttribDivisor(2+j,1)
    }
    return {matrices,draw(){
      gl.bindVertexArray(vao)
      gl.bindBuffer(gl.ARRAY_BUFFER,transforms)
      gl.bufferSubData(gl.ARRAY_BUFFER,0,matrices)
      gl.drawElementsInstanced(gl.TRIANGLES,mesh.index.length,gl.UNSIGNED_SHORT,0,instances)
    }}
  }
  const letters=model.letters.map(m=>batch(m)), splash=count?batch(droplet(),count):null
  if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program) || 'WebGL link failed')
  gl.useProgram(program)
  gl.enable(gl.DEPTH_TEST)
  gl.enable(gl.CULL_FACE)
  const uniform=(name:string)=>gl.getUniformLocation(program,name)
  const view=uniform('modelViewMatrix'),projection=uniform('projectionMatrix')
  const time=uniform('time'),light=uniform('light')
  return {letters,splash:splash!,
    resize(aspect:number,halfWidth=4.38){
      gl.viewport(0,0,gl.drawingBufferWidth,gl.drawingBufferHeight)
      gl.uniformMatrix4fv(projection,false,[1/halfWidth,0,0,0,0,aspect/halfWidth,0,0,0,0,-.1,0,0,0,-1,1])
    },
    draw(matrix:Float32Array<ArrayBuffer>,t:number,x:number,y:number){
      gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT)
      gl.uniformMatrix4fv(view,false,matrix)
      gl.uniform1f(time,t)
      gl.uniform2f(light,x,y)
      letters.forEach(l=>l.draw())
      splash?.draw()
    },
    dispose(){
      buffers.forEach(b=>gl.deleteBuffer(b))
      arrays.forEach(a=>gl.deleteVertexArray(a))
      gl.deleteTexture(texture)
      gl.deleteProgram(program)
    }
  }
}

// Column-major XYZ rotation, per-axis scale and translation.
function pose(m:Float32Array,i:number,x:number,y:number,z:number,
    rx:number,ry:number,rz:number,sx=1,sy=1,sz=1){
  const a=Math.cos(rx),b=Math.sin(rx),c=Math.cos(ry),d=Math.sin(ry),e=Math.cos(rz),f=Math.sin(rz)
  m[i]=c*e*sx; m[i+1]=(a*f+b*d*e)*sx; m[i+2]=(b*f-a*d*e)*sx
  m[i+4]=-c*f*sy; m[i+5]=(a*e-b*d*f)*sy; m[i+6]=(b*e+a*d*f)*sy
  m[i+8]=d*sz; m[i+9]=-b*c*sz; m[i+10]=a*c*sz
  m[i+12]=x; m[i+13]=y; m[i+14]=z; m[i+15]=1
}

function mount(canvas:ClayCanvas){
  const gl=canvas.getContext('webgl2',{alpha:true,antialias:true})
  if(!gl)return
  const model=canvas.model=clayModel()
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
  let renderer=createRenderer(gl,model,drops.length)
  const view=new Float32Array(16),light={x:0,y:0}
  let pitch=.105,yaw=0
  let portrait=false
  let frame=0,visible=false,last=0,x=0,y=0
  let t=0,top=0,height=1
  const spread=[.61,1,.25]
  const reduce=matchMedia('(prefers-reduced-motion: reduce)')
  function draw(now:number){
    frame=0
    if(!visible||document.hidden||gl!.isContextLost())return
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
    yaw+=((reduce.matches?0:x*.115)+Math.sin(t*.61)*.055-yaw)*follow
    pitch+=((reduce.matches?0:y*.06)+.105+.02*Math.sin(t*.93)+scroll*.17-pitch)*follow
    pose(view,0,0,0,-10,pitch,yaw,portrait ? .095 : .015)
    model.letters.forEach((m,i)=>{
      pose(renderer.letters[i].matrices,0,m.x,.032*Math.sin(t*1.42+i*2.3)-.018,0,
        0,Math.sin(t*.78+i*2)*.065,m.z,1,portrait?1.2:1,1)
    })
    drops.forEach(({sx,sy,vx,vy,size,i,j},index)=>{
      const phase=i*2.39+t*(.82+.12*(i%5))-j*.42
      const flight=spread[j]+.105*Math.sin(phase)
      const high=portrait && sy>1
      const reach=high?3.3:1
      const dy=vy*reach
      const radius=size*(high?1.8:1)
      const stretch=1.45+.24*Math.sin(phase+.65)
      pose(renderer.splash.matrices,index*16,
        sx+vx*flight*(high?1.45:1)+.043*Math.sin(phase*1.3),
        sy+dy*flight-.135*flight*flight+(high ? .43 : 0)+j*.044*Math.cos(i*2),
        .46*Math.cos(phase*.72+j),.3*Math.sin(phase),0,
        Math.atan2(-vx,dy-.27*flight)+.10*Math.sin(phase),
        radius/Math.sqrt(stretch),radius*stretch,radius)
    })
    renderer.draw(view,t,light.x,light.y)
    if(!canvas.dataset.ready) canvas.dataset.ready='true'
  }
  function wake(){if(!frame)frame=requestAnimationFrame(draw)}
  function resize(){
    const w=canvas.clientWidth,h=canvas.clientHeight
    if(!w||!h||gl!.isContextLost())return
    top=canvas.getBoundingClientRect().top+scrollY
    height=h
    portrait=h>w
    const ratio=Math.min(2,devicePixelRatio,1850/w)
    const width=Math.floor(w*ratio), pixels=Math.floor(h*ratio)
    if(canvas.width===width && canvas.height===pixels && canvas.dataset.ready)return
    canvas.width=width
    canvas.height=pixels
    renderer.resize(w/h)
    render(performance.now())
  }
  function lost(e:Event){
    e.preventDefault()
    delete canvas.dataset.ready
    cancelAnimationFrame(frame)
    frame=0
  }
  function restore(){
    renderer=createRenderer(gl!,model,drops.length)
    resize()
    wake()
  }
  const bounds=new ResizeObserver(resize)
  const observer=new IntersectionObserver(([entry])=>{
    visible=entry.isIntersecting
    wake()
  })
  function point(e:PointerEvent){
    x=Math.max(-1,Math.min(1,e.clientX/innerWidth*2-1))
    y=Math.max(-1,Math.min(1,e.clientY/innerHeight*2-1))
  }
  function reset(){x=0;y=0}
  resize()
  bounds.observe(canvas)
  observer.observe(canvas)
  addEventListener('pointermove',point)
  document.documentElement.addEventListener('pointerleave',reset)
  canvas.addEventListener('webglcontextlost',lost)
  canvas.addEventListener('webglcontextrestored',restore)
  document.addEventListener('visibilitychange',wake)
  reduce.addEventListener('change',wake)
  return ()=>{
    bounds.disconnect();observer.disconnect();cancelAnimationFrame(frame)
    removeEventListener('pointermove',point)
    document.documentElement.removeEventListener('pointerleave',reset)
    canvas.removeEventListener('webglcontextlost',lost)
    canvas.removeEventListener('webglcontextrestored',restore)
    document.removeEventListener('visibilitychange',wake)
    reduce.removeEventListener('change',wake)
    renderer.dispose()
  }
}

// The inline bundle runs in the head. Start as soon as the parser creates
// the canvas, before the first paint, even with a streamed HTML response.
function start(){
  const canvas=document.querySelector<ClayCanvas>('.sculpture canvas')
  if(!canvas)return
  parser.disconnect()
  const stop=mount(canvas)
  if(import.meta.hot && stop)import.meta.hot.dispose(stop)
}
const parser=new MutationObserver(start)
parser.observe(document,{childList:true,subtree:true})
start()

// Share the exact hero model with the lettering in the second scene.
export function title(c:HTMLCanvasElement){
  const model=document.querySelector<ClayCanvas>('.sculpture canvas')?.model
  if(!model)return
  const gl=c.getContext('webgl2',{alpha:true,antialias:true})
  if(!gl)return
  const view=new Float32Array(16)
  pose(view,0,0,0,-10,.12,-.05,.05)
  let renderer=createRenderer(gl,model,0)
  function paint(){
    const w=Math.round(c.clientWidth*Math.min(devicePixelRatio,2))
    const h=Math.round(c.clientHeight*Math.min(devicePixelRatio,2))
    if(!w||!h)return
    c.width=w;c.height=h
    renderer.resize(w/h,3.55)
    model!.letters.forEach((m,i)=>pose(renderer.letters[i].matrices,0,m.x,0,0,0,0,m.z))
    renderer.draw(view,0,0,0)
    c.dataset.ready='true'
  }
  function restore(){renderer=createRenderer(gl!,model!,0);paint()}
  c.addEventListener('webglcontextrestored',restore)
  const bounds=new ResizeObserver(paint)
  bounds.observe(c)
  return ()=>{bounds.disconnect();renderer.dispose();c.removeEventListener('webglcontextrestored',restore)}
}
