// Analytic UV preview on the CPU. Reuse the projection until the user orbits.
import {frameAt} from "./material-model.mjs";
export function projection(canvas){
  let sequence,frames,layers;
  const ctx=canvas.getContext("2d");
  const side=canvas.width=canvas.height=192;
  const checker=[[52,62,71],[39,47,56]];
  const image=ctx.createImageData(side,side);
  const lookup=new Int32Array(side*side),shade=new Float32Array(side*side);
  const coords=new Float32Array(lookup.length*2);
  const sphere=new Float32Array(coords.length);
  let fx,frame,startTime=0;
  let kind="sphere",angle=0.56,map,start;
  const wrap=x=>Math.min(127,Math.floor((x-Math.floor(x))*128));
  function geometry(){
    lookup.fill(-1);
    const c=Math.cos(angle),s=Math.sin(angle);
    for(let i=0;i<lookup.length;i++){
      const x=2*((i%side+0.5)/side-0.5),y=2*(0.5-(Math.floor(i/side)+0.5)/side);
      let u,v,light=1;
      sphere[2*i]=0.5+0.5*x;sphere[2*i+1]=0.5-0.5*y;
      if(kind==="sphere"){
        const a=x/0.92,b=y/0.92;
        if(a*a+b*b>1)continue;
        const z=Math.sqrt(1-a*a-b*b);
        sphere[2*i]=0.5+Math.atan2(2*a*z,2*z*z-1)/(2*Math.PI);
        sphere[2*i+1]=0.5-Math.asin(Math.max(-1,Math.min(1,2*b*z)))/Math.PI;
        u=0.5+(Math.atan2(a,z)+angle)/(Math.PI*2);
        v=0.5-Math.asin(b)/Math.PI;
        light=0.44+0.69*Math.max(0,-0.45*a+0.6*b+0.65*z);
      }else if(kind==="plane"){
        if(Math.max(Math.abs(x),Math.abs(y))>0.91)continue;
        u=x/1.82+0.5;v=0.5-y/1.82;
      }else{
        // Orthographic ray / rotated box intersection, local face mapping.
        const r=0.39,h=Math.sqrt(1-r*r);
        const o=[c*x+s*r*y,h*y,s*x-c*r*y],d=[-s*h,r,c*h];
        let near=-Infinity,far=Infinity,face=0;
        for(let k=0;k<3;k++){
          const a=(-0.59-o[k])/(d[k]||1e-10),b=(0.59-o[k])/(d[k]||1e-10);
          near=Math.max(near,Math.min(a,b));
          if(Math.max(a,b)<far){far=Math.max(a,b);face=k;}
        }
        if(near>far)continue;
        const p=o.map((n,k)=>(n+far*d[k])/1.18);
        u=0.5+(face===0?-p[2]:p[0])*(face===1?1:Math.sign(d[face]));
        v=0.5+(face===1?p[2]:-p[1]);
        light=0.60+0.46*Math.max(0,Math.sign(d[face])*[-0.45*c-0.65*s,0.85,0.65*c-0.45*s][face]);
      }
      lookup[i]=4*(wrap(v)*128+wrap(u));
      shade[i]=light;
      coords[2*i]=u;coords[2*i+1]=v;
    }
    paint();
  }
  function animate(){
    if(!canvas.isConnected)return;
    if(!document.hidden&&canvas.offsetWidth)paint();
    frame=requestAnimationFrame(animate);
  }
  function paint(){
    if(!map)return;
    const t=(performance.now()-startTime)/1000,tau=2*Math.PI;
    if(sequence){
      const i=frameAt(sequence,t),stride=frames.length/sequence.count;
      map=frames.subarray(stride*i,stride*(i+1));
    }
    const a=fx?tau*t*fx[2]:0,c=Math.cos(a),s=Math.sin(a);
    const offset=k=>0.5+t*fx[k]+fx[10+k]*Math.sin(tau*(t*fx[8+k]+fx[24+k]));
    const du=fx?offset(0):0,dv=fx?offset(1):0;
    const f=fx?0.5-0.5*Math.cos(tau*(t*fx[15]+fx[19])):0;
    const tint=fx?[0,1,2].map(i=>fx[12+i]*(1-f)+fx[16+i]*f):[1,1,1];
    for(let i=0;i<lookup.length;i++){
      let j=lookup[i],light=shade[i],spec=0;
      if(j<0){image.data[4*i+3]=0;continue;}
      let j2=0,weight=0,j3=0,strength=0;
      const dual=layers?.[2]===5;
      const gradient=(i%side)/(side-1);
      if(fx){
        const u=(coords[2*i]-0.5)*fx[4]+fx[6],v=(coords[2*i+1]-0.5)*fx[5]+fx[7];
        const x=sphere[2*i],y=sphere[2*i+1];
        const r=dual?0:fx[3];
        j=4*(wrap((s*u+c*v+dv)*(1-r)+y*r)*128+wrap((c*u-s*v+du)*(1-r)+x*r));
        if(layers){
          const pan=layers[0]===-2||layers[0]===-5;
          const su=pan?c*u-s*v+du+layers[1]*t:x,sv=pan?s*u+c*v+dv+layers[3]*t:y;
          j2=65536+4*(wrap(sv)*128+wrap(su));
          weight=map[131072+j+3]/255;
          if(layers[0]===-8||layers[0]===-9)j2=65536+j;
          if(layers[0]===-9&&layers[1])weight=1-weight;
          if(layers[0]===-4||layers[0]===-10){
            j2=65536+j;
            weight=layers[1]?1-gradient:gradient;
          }
          if(dual){
            j3=196608+4*(wrap(y)*128+wrap(x));
            strength=fx[3]*16*map[262144+j+3]/255;
          }
        }
        const normal=(layers?.[2]??1)*65536;
        if(map.length>normal)light+=fx[23]*0.002*(map[normal+j+1]-map[normal+j]);
        spec=fx[21]*Math.pow(Math.max(0,light-0.12),3+24*(1-fx[20]))*(1-0.8*fx[20]);
        light=Math.max(0,light*(1-0.5*fx[21])+fx[22]);
      }
      const alpha=map[(layers?.[0]===-11?j2:j)+3],mode=fx?.[26];
      // Canvas putImageData replaces the destination. For additive materials
      // composite against the same checkerboard as .mat-side canvas.
      const bg=mode===3?checker[((i%side>>3)^(Math.floor(i/side)>>3))&1]:null;
      for(let k=0;k<3;k++){
        let value=map[j+k];
        if(layers?.[0]===-7)value=255*gradient;
        else if(layers?.[0]===-8)value=value*map[j2+k]/255*layers[1];
        else if(layers&&layers[0]!==-11)value=layers[0]===-1?value+map[j2+k]*weight*layers[1]:value*(1-weight)+map[j2+k]*weight;
        if(dual)value+=map[j3+k]*strength;
        const rgb=value*(light+spec)*tint[k];
        image.data[4*i+k]=bg?bg[k]+rgb*alpha/255:rgb;
      }
      image.data[4*i+3]=(mode===1||mode===4)&&alpha<255*fx[27]?0:mode===0||mode===1||bg?255:alpha;
    }
    ctx.putImageData(image,0,0);
  }
  canvas.onpointerdown=e=>{canvas.setPointerCapture(e.pointerId);start=[e.clientX,angle];};
  canvas.onpointermove=e=>{if(start){angle=start[1]+(e.clientX-start[0])/54;geometry();}};
  canvas.onlostpointercapture=()=>{start=null;};
  geometry();
  return {shape(value){kind=value;geometry();},update(bytes,profile,clip,stack){
    layers=stack;
    sequence=clip;frames=bytes;
    if(frame!=null)cancelAnimationFrame(frame);
    map=bytes;fx=profile;startTime=performance.now();paint();
    if(sequence||layers?.[0]===-2||layers?.[0]===-5||fx&&[0,1,2,8,9,15].some(i=>fx[i]))frame=requestAnimationFrame(animate);
  }};
}
