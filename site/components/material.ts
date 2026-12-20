export type Point = [number,number,number]
export type Finish = 'vinyl'|'steel'|'brass'|'saffron'|'signal'|'leather'
export const finishes:Record<Finish,number[]> = {
  vinyl:[.105,.098,.095,.25], steel:[.62,.61,.59,1], brass:[.99,.72,.29,1],
  saffron:[1,.76,.025,.28],signal:[1,.255,.035,.3],leather:[.09,.086,.084,.15]
}

export type Shape =
  | {kind:'tube'; radius:number; path:Point[]}
  | {kind:'barrel'; top:number; bottom:number; height:number}
  | {kind:'pad'; radius:number; tube:number}
export type Part={shape:Shape; matrix:number[]; normal:number[]; finish:Finish}
export type Studio={phones:Part[];leads:Part[]}

export const fragment=`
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
