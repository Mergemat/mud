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
  return surface(positions,triangles)
}

function surface(coords:number[], faces:number[]){
  const position=new Float32Array(coords), index=new Uint16Array(faces)
  const normal=new Float32Array(position.length)
  for(let i=0;i<index.length;i+=3){
    const a=index[i]*3,b=index[i+1]*3,c=index[i+2]*3
    const u=position[b]-position[a],v=position[b+1]-position[a+1],w=position[b+2]-position[a+2]
    const x=position[c]-position[a],y=position[c+1]-position[a+1],z=position[c+2]-position[a+2]
    for(let j=i;j<i+3;j++){
      const k=index[j]*3
      normal[k]+=v*z-w*y
      normal[k+1]+=w*x-u*z
      normal[k+2]+=u*y-v*x
    }
  }
  for(let k=0;k<normal.length;k+=3){
    const length=Math.sqrt(normal[k]**2+normal[k+1]**2+normal[k+2]**2)||1
    normal[k]/=length; normal[k+1]/=length; normal[k+2]/=length
  }
  return {position,normal,index}
}

// A single tapered bead, instanced along every splash trajectory.
export function droplet(){
  const coords:number[]=[],faces:number[]=[]
  for(let j=0;j<=12;j++){
    const y=Math.cos(Math.PI*j/12), r=Math.sin(Math.PI*j/12)*(1+.24*y)
    for(let i=0;i<16;i++){
      const a=i*Math.PI/8
      coords.push(-Math.cos(a)*r+.14*y*y,y,Math.sin(a)*r)
      if(j===0)continue
      const u=j*16+i,v=j*16+(i+1)%16
      if(j!==1)faces.push(v-16,u-16,v)
      if(j!==12)faces.push(u-16,u,v)
    }
  }
  return surface(coords,faces)
}

export function clayModel(){
  let seed=17
  const bytes=new Uint8Array(32*32*32*4)
  for(let i=0;i<bytes.length;i++)bytes[i]=(seed=Math.imul(1664525,seed)+1013904223|0)>>>24
  return {
    bytes,
    letters:[0,1,2].map(i=>({...letter(i),x:[-2.27,.16,2.41][i],z:[.025,-.035,.03][i]})),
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
  }
}

// The deferred Three.js studio reuses the hero meshes and exact same glaze.
export type ClayCanvas=HTMLCanvasElement & {model?:ReturnType<typeof clayModel>}
