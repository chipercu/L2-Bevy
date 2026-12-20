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
    const [op,k,count,w]=layers??[],axes=op===-12,spin=op===-13;
    const animatedLayer=op===-23?Math.floor(t*k)%(count-2):0;
    const moving=op===-20||op===-21;
    const dual=count===5||(moving&&count===4);
    const pair=op===-16||op===-17||op===-18||moving;
    const projected=fx&&!dual&&fx[3]!==0;
    const phase=fx?t*Math.abs(fx[15])+fx[19]:0;
    const f=fx?.[15]<0?1-Math.abs(2*(phase-Math.floor(phase))-1):0.5-0.5*Math.cos(tau*phase);
    const a=fx?tau*(spin?(k===1?t:1)*fx[2]+(k===2?fx[11]*Math.sin(tau*(t*fx[10]+fx[24])):0):t*fx[2]):0;
    const c=Math.cos(a),s=Math.sin(a);
    const tilt=spin?tau*(k===1?t:1):0;
    const cp=spin?Math.cos(tilt*fx[8]):1,sp=spin?Math.sin(tilt*fx[8]):0;
    const cr=spin?Math.cos(tilt*fx[9]):1,sr=spin?Math.sin(tilt*fx[9]):0;
    const wave=i=>{
      if(!fx||spin)return x=>x;
      const p=t*fx[8+i]+fx[24+i],amp=fx[10+i],d=amp*Math.sin(tau*p);
      const mode=axes?(i?k>>2:k%4):0;
      if(mode===1||mode===2)return x=>x+(x-fx[i])*(mode===1?d:Math.abs(d));
      const h=Math.sin(Math.floor(p)*12.9898)*43758.5453;
      const off=mode===3?amp*(2*(h-Math.floor(h))-1):d+(axes?0:t*fx[i]);
      return x=>x+off;
    };
    const waveU=wave(0),waveV=wave(1);
    const tint=fx?[0,1,2].map(i=>fx[12+i]*(1-f)+fx[16+i]*f):[1,1,1];
    for(let i=0;i<lookup.length;i++){
      let j=lookup[i],light=shade[i],spec=0;
      if(j<0){image.data[4*i+3]=0;continue;}
      let j2=0,weight=0,j3=0,strength=0,alphaAt;
      const gradient=(i%side)/(side-1);
      if(fx){
        const px=spin?fx[0]:0.5,py=spin?fx[1]:0.5;
        const u=(coords[2*i]-0.5)*fx[4]+fx[6]+0.5-px,v=(coords[2*i+1]-0.5)*fx[5]+fx[7]+0.5-py;
        let x=sphere[2*i],y=sphere[2*i+1];
        if(spin&&projected){
          const az=(x-0.5)*tau,el=(0.5-y)*Math.PI;
          const rx=Math.sin(az)*Math.cos(el),ry=Math.sin(el),rz=Math.cos(az)*Math.cos(el);
          const by=cp*ry-sp*rz,bz=sp*ry+cp*rz,bx=c*rx-s*bz;
          x=0.5+Math.atan2(cr*bx-sr*by,s*rx+c*bz)/tau;
          y=0.5-Math.asin(Math.max(-1,Math.min(1,sr*bx+cr*by)))/Math.PI;
        }
        if(axes&&projected){x=waveU(x);y=waveV(y);}
        const r=projected?fx[3]:0;
        const aU=waveU(c*u-s*v+px)*(1-r)+x*r,aV=waveV(s*u+c*v+py)*(1-r)+y*r;
        j=4*(wrap(aV)*128+wrap(aU));
        if(layers&&count>1){
          const env=4*(wrap(y)*128+wrap(x));
          const pan=op===-2||op===-5||moving;
          const same=pair||op===-14||op===-8||op===-9||op===-4||op===-10;
          j2=65536+(pan?4*(wrap(aV+w*t)*128+wrap(aU+k*t)):same?j:env);
          if(count>=3)weight=map[131072+j+3]/255;
          if(op===-23){j2=(count-2)*65536+env;weight=map[(count-1)*65536+j+3]/255;}
          if(op===-9&&(k===1||k>=7)||op===-14&&k)weight=1-weight;
          if(op===-4||op===-10||op===-16||op===-17)weight=k?1-gradient:gradient;
          if(op===-19||op===-11)alphaAt=(op===-19?3:1)*65536+env;
          if(count===5||pair&&count===4){
            j3=(count-2)*65536+env;
            strength=(op===-5||op===-6||moving?fx[3]*16:w)*map[(count-1)*65536+j+3]/255;
          }
        }
        const normal=(layers?.[2]??1)*65536;
        if(map.length>normal)light+=fx[23]*0.002*(map[normal+j+1]-map[normal+j]);
        spec=fx[21]*Math.pow(Math.max(0,light-0.12),3+24*(1-fx[20]))*(1-0.8*fx[20]);
        light=Math.max(0,light*(1-0.5*fx[21])+fx[22]);
      }
      if(op===-23)j+=animatedLayer*65536;
      const alpha=op===-15?255*gradient:map[(alphaAt??j)+3],mode=fx?.[26];
      // Canvas putImageData replaces the destination. For additive materials
      // composite against the same checkerboard as .mat-side canvas.
      const bg=mode===3?checker[((i%side>>3)^(Math.floor(i/side)>>3))&1]:null;
      for(let k=0;k<3;k++){
        let value=map[j+k];
        if(op===-7)value=255*gradient;
        else if(op===-8||op===-18)value=value*map[j2+k]/255*layers[1];
        else if(op===-23)value+=map[j2+k]*weight*w;
        else if(op===-20)value=value*map[j2+k]/255;
        else if(op===-21)value+=map[j2+k];
        else if(op===-1||op===-19||op===-22)value+=map[j2+k]*weight*layers[1];
        else if(axes||spin){if(count===3)value+=map[j2+k]*weight*w;}
        else if(layers&&op!==-11&&op!==-15){
          value=value*(1-weight)+map[j2+k]*weight*(op===-14?tint[k]:1);
          if(op===-9&&layers[1]>=2)value*=(layers[1]-2)%5;
        }
        if(strength)value+=map[j3+k]*strength;
        const rgb=value*(light+spec)*(op===-14?1:tint[k]);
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
  return {shape(value){kind=value;geometry();},clear(){
    if(frame!=null)cancelAnimationFrame(frame);
    frame=null;map=frames=sequence=null;
    ctx.clearRect(0,0,side,side);
  },update(bytes,profile,clip,stack){
    layers=stack;
    sequence=clip;frames=bytes;
    if(frame!=null)cancelAnimationFrame(frame);
    map=bytes;fx=profile;startTime=performance.now();paint();
    if(sequence||[-2,-5,-20,-21,-23].includes(layers?.[0])||fx&&[0,1,2,8,9,10,15].some(i=>fx[i]))frame=requestAnimationFrame(animate);
  }};
}
