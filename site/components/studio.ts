import {fragment,finishes,type Part,type Point,type Shape,type Studio} from './material'
import {title} from './sculpture'

function coils(halfHeight:number):Part[]{
  const span=Math.max(450,halfHeight+70)
  const turns=Math.ceil(span/36)
  return [-1,1].map(sign=>{
    const path=Array.from({length:turns*72+1},(_,i):Point=>{
      const a=i/(turns*72),u=a*2*turns*Math.PI
      return [sign*(550+65*Math.cos(u)+105*Math.sin(a*6+1)),span*(1-2*a)+38*Math.sin(u),65*Math.sin(u)]
    })
    return {shape:{kind:'tube',radius:11,path},finish:sign===1?'signal':'saffron',
      matrix:[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],normal:[1,0,0,0,1,0,0,0,1]}
  })
}

function unit(x:number,y:number,z:number):Point{
  const r=Math.hypot(x,y,z)||1
  return [x/r,y/r,z/r]
}
function cross([x,y,z]:Point,[a,b,c]:Point){
  return unit(y*c-z*b,z*a-x*c,x*b-y*a)
}

// All studio geometry consists of rings. Parallel transport keeps the tube
// cross sections continuous through bends. Duplicate rims keep cap normals sharp.
function surface(shape:Shape){
  const vertices:number[]=[],indices:number[]=[]
  const sides=shape.kind==='barrel'?48:20
  function ring([x,y,z]:Point,r:number,u:Point,v:Point,axis:Point,tilt=0){
    const start=vertices.length/6
    for(let j=0;j<sides;j++){
      const a=j*2*Math.PI/sides,c=Math.cos(a),s=Math.sin(a)
      const dx=u[0]*c+v[0]*s,dy=u[1]*c+v[1]*s,dz=u[2]*c+v[2]*s
      const side=Math.sqrt(Math.max(0,1-tilt*tilt))
      vertices.push(x+r*dx,y+r*dy,z+r*dz,
        dx*side+axis[0]*tilt,dy*side+axis[1]*tilt,dz*side+axis[2]*tilt)
      if(start){
        const l=start+j,h=start+(j+1)%sides
        indices.push(l-sides,h-sides,l,h-sides,h,l)
      }
    }
  }
  if(shape.kind==='barrel'){
    const {bottom,top,height}=shape
    const slope=(bottom-top)/Math.hypot(height,top-bottom)
    for(const [sign,r,tilt] of [[-1,0,-1],[-1,bottom,-1],[-1,bottom,slope],
          [1,top,slope],[1,top,1],[1,0,1]]){
      ring([0,sign*height/2,0],r,[1,0,0],[0,0,1],[0,1,0],tilt)
    }
  }else if(shape.kind==='pad'){
    for(let j=0;j<=96;j++){
      const a=j*2*Math.PI/96,c=Math.cos(a),s=Math.sin(a)
      ring([shape.radius*c,shape.radius*s,0],shape.tube,[c,s,0],[0,0,1],[-s,c,0])
    }
  }else{
    const path=shape.path
    let u:Point=[0,0,1]
    path.forEach((p,i)=>{
      const a=path[i-1]||p,b=path[i+1]||p
      const dir=unit(b[0]-a[0],b[1]-a[1],b[2]-a[2])
      const v=cross(dir,u)
      u=cross(v,dir)
      ring(p,shape.radius,u,v,dir)
    })
  }
  return {vertices:new Float32Array(vertices),indices:new Uint32Array(indices)}
}

function renderer(gl:WebGL2RenderingContext){
  const program=gl.createProgram()!
  function shader(type:number,body:string){
    const s=gl.createShader(type)!
    gl.shaderSource(s,'#version 300 es\nprecision highp float;\n'+body)
    gl.compileShader(s)
    gl.attachShader(program,s)
    gl.deleteShader(s)
  }
  shader(gl.VERTEX_SHADER,`
    layout(location=0) in vec3 position;
    layout(location=1) in vec3 normal;
    uniform mat4 model;
    uniform mat3 normals;
    uniform float aspect;
    out vec3 N,P;
    void main(){
      P=position;
      N=normals*normal;
      vec3 p=(model*vec4(position,1.)).xyz;
      gl_Position=vec4(p.x/600.,p.y*aspect/600.,-p.z/1000.,1.);
    }`)
  shader(gl.FRAGMENT_SHADER,'out vec4 colorOut;\n#define gl_FragColor colorOut\n#define varying in\n'+fragment)
  gl.linkProgram(program)
  if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program)||'Studio shader')
  gl.useProgram(program)
  gl.enable(gl.DEPTH_TEST)
  const loc=(name:string)=>gl.getUniformLocation(program,name)
  const model=loc('model'),normals=loc('normals'),color=loc('surface'),aspect=loc('aspect')
  const grain=loc('grain')
  const meshes=new Map<Shape,{vao:WebGLVertexArrayObject; buffers:WebGLBuffer[]; count:number}>()
  function mesh(shape:Shape){
    const {vertices,indices}=surface(shape)
    const vao=gl.createVertexArray()!
    gl.bindVertexArray(vao)
    const buffers=[gl.createBuffer()!,gl.createBuffer()!]
    gl.bindBuffer(gl.ARRAY_BUFFER,buffers[0])
    gl.bufferData(gl.ARRAY_BUFFER,vertices,gl.STATIC_DRAW)
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,buffers[1])
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,indices,gl.STATIC_DRAW)
    for(let i=0;i<2;i++){
      gl.enableVertexAttribArray(i)
      gl.vertexAttribPointer(i,3,gl.FLOAT,false,24,i*12)
    }
    const data={vao,buffers,count:indices.length}
    meshes.set(shape,data)
    return data
  }
  function clear(){
    meshes.forEach(({vao,buffers})=>{
      gl.deleteVertexArray(vao)
      buffers.forEach(b=>gl.deleteBuffer(b))
    })
    meshes.clear()
  }
  return {
    draw(parts:Part[],ratio:number){
      gl.viewport(0,0,gl.drawingBufferWidth,gl.drawingBufferHeight)
      gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT)
      gl.uniform1f(aspect,ratio)
      for(const part of parts){
        const m=meshes.get(part.shape)??mesh(part.shape)
        gl.bindVertexArray(m.vao)
        gl.uniformMatrix4fv(model,false,part.matrix)
        gl.uniformMatrix3fv(normals,false,part.normal)
        gl.uniform4fv(color,finishes[part.finish])
        gl.uniform1f(grain,part.finish==='leather'?.053:.012)
        gl.drawElements(gl.TRIANGLES,m.count,gl.UNSIGNED_INT,0)
      }
    },
    clear, dispose(){clear();gl.deleteProgram(program)}
  }
}

export function studio(data:Studio){
  const resize=new ResizeObserver(entries=>entries.forEach(({target})=>paint(target as HTMLCanvasElement)))
  const renders=new Map<HTMLCanvasElement,ReturnType<typeof renderer>>()
  function paint(c:HTMLCanvasElement){
    const w=Math.min(2200,Math.round(c.clientWidth*Math.min(devicePixelRatio,2)))
    const h=Math.round(w*c.clientHeight/c.clientWidth)
    if(!w||!h||c.width===w&&c.height===h&&c.dataset.ready)return
    c.width=w; c.height=h
    let scene=renders.get(c)
    if(!scene){
      const gl=c.getContext('webgl2',{alpha:true,antialias:true})
      if(!gl)return
      scene=renderer(gl)
      renders.set(c,scene)
    }
    if(c.dataset.prop==='coils'){
      scene.clear()
      scene.draw(coils(600*h/w),w/h)
    }else scene.draw(c.dataset.prop==='leads'?data.leads:data.phones,w/h)
    c.dataset.ready='true'
  }
  function restore(e:Event){
    const c=e.target as HTMLCanvasElement
    renders.delete(c)
    delete c.dataset.ready
    paint(c)
  }
  const seen=new Set<HTMLCanvasElement>()
  // Warm offscreen programs after the hero paints. On a deep link,
  // prioritize the visible section and prepare the others one per frame.
  const pending=new Set<HTMLCanvasElement>()
  let frame=0,stopTitle:(()=>void)|undefined
  function start(c:HTMLCanvasElement){
    pending.delete(c)
    resize.observe(c)
    if(c.dataset.prop==='leads')stopTitle=title(document.querySelector<HTMLCanvasElement>('.mud-type canvas')!)
  }
  function warm(){
    frame=0
    for(const c of pending){
      const rect=c.getBoundingClientRect()
      if(rect.bottom>0 && rect.top<innerHeight)start(c)
    }
    const next=pending.values().next().value
    if(next)start(next)
    if(pending.size)frame=requestAnimationFrame(warm)
  }
  function attach(){
    for(const c of document.querySelectorAll<HTMLCanvasElement>('canvas[data-prop]')){
      if(seen.has(c))continue
      seen.add(c)
      c.addEventListener('webglcontextrestored',restore)
      const rect=c.getBoundingClientRect()
      if((rect.bottom>0&&rect.top<innerHeight)||c.closest('section')?.matches(':target'))start(c)
      else pending.add(c)
    }
    if(pending.size&&!frame)frame=requestAnimationFrame(()=>{frame=requestAnimationFrame(warm)})
    if(document.querySelector('[data-prop=phones]'))parser.disconnect()
  }
  const parser=new MutationObserver(attach)
  parser.observe(document,{childList:true,subtree:true})
  attach()
  return ()=>{
    parser.disconnect()
    cancelAnimationFrame(frame)
    stopTitle?.()
    resize.disconnect()
    seen.forEach(c=>c.removeEventListener('webglcontextrestored',restore))
    renders.forEach(r=>r.dispose())
  }
}
