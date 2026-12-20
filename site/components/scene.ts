// Compile the Three.js scene graph to compact sweep paths and transforms.
// No triangle buffers, scene graph or general renderer cross the network.
import {CatmullRomCurve3, CylinderGeometry, Group, Mesh, TorusGeometry, TubeGeometry,
  Matrix3, Vector3, MeshBasicMaterial} from 'three'
import type {Finish,Point,Part,Shape} from './material'

function kit(){
  const materials=new Map<Finish,MeshBasicMaterial>()
  function part(parent:Group, geometry:CylinderGeometry|TorusGeometry|TubeGeometry, key:Finish){
    if(!materials.has(key))materials.set(key,new MeshBasicMaterial({name:key}))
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
  function assemble(kind:string){
    const g=new Group()
    if(kind==='leads'){
      lead(g,[[-810,73,3],[-543,50,4],[-452,-22,10],[-463,-75,14],[-516,-71,17],[-524,-20,22],[-456,48,30],[-399,55,30]],'vinyl')
      lead(g,[[790,-51,-6],[526,-65,-4],[468,4,2],[488,69,6],[550,64,11],[552,4,15],[486,-33,24],[406,-46,24]],'signal')
    }else headphones(g)
    return g
  }
  return assemble
}

function compile(group:Group){
  const result:Part[]=[]
  group.updateMatrixWorld()
  group.traverse(mesh=>{
    if(!(mesh instanceof Mesh))return
    const g=mesh.geometry, p=g.parameters
    let shape:Shape
    if(g instanceof TubeGeometry){
      const path=p.path.getPoints(Math.min(110,p.tubularSegments)).map((v:Vector3)=>v.toArray())
      shape={kind:'tube',radius:p.radius,path}
    }else if(g instanceof CylinderGeometry){
      shape={kind:'barrel',top:p.radiusTop,bottom:p.radiusBottom,height:p.height}
    }else{
      shape={kind:'pad',radius:p.radius,tube:p.tube}
    }
    result.push({shape,matrix:mesh.matrixWorld.toArray(),
      normal:new Matrix3().getNormalMatrix(mesh.matrixWorld).toArray(),
      finish:mesh.material.name as Finish})
    g.dispose()
  })
  return result
}

export function studioData(){
  const assemble=kit()
  const data={leads:compile(assemble('leads')),phones:compile(assemble('phones'))}
  return JSON.stringify(data,(_,v)=>typeof v==='number'?Math.round(v*10000)/10000:v)
}
