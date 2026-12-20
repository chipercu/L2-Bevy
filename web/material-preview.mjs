// Analytic UV preview on the CPU. Reuse the projection until the user orbits.
export function projection(canvas){
  const ctx=canvas.getContext("2d");
  const side=canvas.width=canvas.height=192;
  const image=ctx.createImageData(side,side);
  const lookup=new Int32Array(side*side),shade=new Float32Array(side*side);
  let kind="sphere",angle=0.56,map,start;
  const wrap=x=>Math.min(127,Math.floor((x-Math.floor(x))*128));
  function geometry(){
    lookup.fill(-1);
    const c=Math.cos(angle),s=Math.sin(angle);
    for(let i=0;i<lookup.length;i++){
      const x=2*((i%side+0.5)/side-0.5),y=2*(0.5-(Math.floor(i/side)+0.5)/side);
      let u,v,light=1;
      if(kind==="sphere"){
        const a=x/0.92,b=y/0.92;
        if(a*a+b*b>1)continue;
        const z=Math.sqrt(1-a*a-b*b);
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
    }
    paint();
  }
  function paint(){
    if(!map)return;
    for(let i=0;i<lookup.length;i++){
      const j=lookup[i];
      if(j<0){image.data[4*i+3]=0;continue;}
      for(let k=0;k<3;k++)image.data[4*i+k]=map[j+k]*shade[i];
      image.data[4*i+3]=map[j+3];
    }
    ctx.putImageData(image,0,0);
  }
  canvas.onpointerdown=e=>{canvas.setPointerCapture(e.pointerId);start=[e.clientX,angle];};
  canvas.onpointermove=e=>{if(start){angle=start[1]+(e.clientX-start[0])/54;geometry();}};
  canvas.onlostpointercapture=()=>{start=null;};
  geometry();
  return {shape(value){kind=value;geometry();},update(bytes){map=bytes;paint();}};
}
