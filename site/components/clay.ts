import {BufferGeometry, Float32BufferAttribute} from 'three'

// Inflated strokes and tapered drips. Round their intersections in the field
// before meshing, so the highlights run continuously over the joints.
type Stroke = [number,number,number,number,number,number?]
const letters: Stroke[][] = [
  [[-.88,-.76,-.8,.77,.38],[-.8,.77,.01,-.13,.35],[.01,-.13,.8,.77,.35],[.8,.77,.87,-.75,.38],
    [-.24,.02,-.29,-.86,.16,.085],[-.97,-.63,-1,-1.19,.19,.10],[.71,-.64,.53,-1.03,.16,.075]],
  [[-.69,.77,-.68,-.32,.39],[-.68,-.32,-.49,-.62,.39],[-.49,-.62,-.21,-.77,.39],
    [-.21,-.77,.21,-.77,.39],[.21,-.77,.49,-.62,.39],[.49,-.62,.68,-.32,.39],[.68,-.32,.69,.77,.39],
    [.56,-.43,.68,-1.20,.16,.086],[-.44,-.63,-.62,-1.12,.16,.075]],
  [[-.65,-.75,-.65,.75,.385],[-.65,.75,-.08,.75,.38],[-.08,.75,.34,.58,.38],[.34,.58,.59,.3,.38],
    [.59,.3,.62,-.2,.38],[.62,-.2,.41,-.56,.38],[.41,-.56,.03,-.75,.38],[.03,-.75,-.65,-.75,.38],
    [.77,-.32,.77,-1.03,.14,.057],[.8,-.37,.98,-.86,.13,.065]]
]

export function letter(index:number) {
  const strokes=letters[index]
  const step=.042, cx=34, cy=36, cz=14
  const width=2*cx+1, height=2*cy+1, plane=width*height, depth=2*cz+1
  const field=new Float32Array(plane*depth)
  const id=new Int32Array(field.length)
  const positions:number[]=[], triangles:number[]=[]
  const stride=[1,width,plane]
  // A stroke has the same projection at every depth. Compute it once
  // per column, then mirror the untextured shape about the centre plane.
  const radii=new Float64Array(strokes.length)
  const widths=new Float64Array(strokes.length)
  for(let j=0;j<height;j++) for(let i=0;i<width;i++){
    const x=(i-cx)*step, y=(j-cy)*step
    for(let m=0;m<strokes.length;m++){
      const s=strokes[m]
      const dx=s[2]-s[0], dy=s[3]-s[1]
      const t=Math.min(1,Math.max(0,((x-s[0])*dx+(y-s[1])*dy)/(dx*dx+dy*dy)))
      const a=x-s[0]-t*dx, b=y-s[1]-t*dy
      radii[m]=a*a+b*b
      widths[m]=s[4]+t*((s[5]??s[4])-s[4])
    }
    const ripple=.012*Math.sin(x*7+index*8+y*3)
    const grain=.006*Math.sin(y*17+x*5)
    const center=cz*plane+j*width+i
    for(let k=0;k<=cz;k++){
      const z=k*step, z2=z*z
      let d=4
      for(let m=0;m<strokes.length;m++){
        const r2=radii[m]
        const f=Math.sqrt(r2+z2-.89*r2*z2/(r2+z2+.0001))-widths[m]
        const h=Math.max(.115-Math.abs(f-d),0)
        d=Math.min(d,f)-h*h/.46
      }
      field[center+k*plane]=d+ripple*Math.cos(y*6+z*5)+grain*Math.cos(x*14-z*8)
      field[center-k*plane]=d+ripple*Math.cos(y*6-z*5)+grain*Math.cos(x*14+z*8)
    }
  }
  // Surface nets: one vertex per crossing cell, one quad per crossed edge.
  for(let k=0;k<depth-1;k++) for(let j=0;j<height-1;j++) for(let i=0;i<width-1;i++){
    const n=i+j*width+k*plane
    if(Math.abs(field[n])>step*2.2)continue
    let count=0,x=0,y=0,z=0
    for(let q=0;q<8;q++){
      const a=q&1,b=(q>>1)&1,c=q>>2
      const corner=n+a+b*width+c*plane, f=field[corner]
      for(let axis=0;axis<3;axis++){
        if(q&(1<<axis))continue
        const g=field[corner+stride[axis]]
        if((g<0)===(f<0))continue
        const t=f/(f-g)
        x+=a+(axis===0?t:0); y+=b+(axis===1?t:0); z+=c+(axis===2?t:0)
        count++
      }
    }
    if(!count)continue
    const a=id[n]=positions.length/3
    positions.push((i-cx+x/count)*step,(j-cy+y/count)*step,(k-cz+z/count)*step)
    for(let axis=0;axis<3;axis++){
      if((field[n]<0)===(field[n+stride[axis]]<0))continue
      const u=stride[(axis+1)%3], v=stride[(axis+2)%3]
      const b=id[n-u],c=id[n-u-v],d=id[n-v]
      if(field[n]<0)triangles.push(a,b,c,a,c,d)
      else triangles.push(a,d,c,a,c,b)
    }
  }
  const mesh=new BufferGeometry()
  mesh.setAttribute('position',new Float32BufferAttribute(positions,3))
  mesh.setIndex(triangles)
  mesh.computeVertexNormals()
  return mesh
}
