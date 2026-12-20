// L2E1. Keep the original bytes of every unedited field, including zone/corona.
const fields=["x","y","z","radius","brightness","hue","saturation","type"];
export function readLights(bytes){
  const data=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
  const count=bytes.length>=8?data.getUint32(4,true):-1;
  if(count<0||count>4096||bytes.length!==8+count*28||data.getUint32(0)!==0x4c324531)
    throw Error("Повреждён файл света");
  return Array.from({length:count},(_,id)=>{
    const start=8+28*id;
    const row=Object.fromEntries(fields.map((key,i)=>[key,i<5?
      data.getFloat32(start+i*4,true):bytes[start+15+i]]));
    return {...row,zone:bytes[start+23],corona:!!bytes[start+25]};
  });
}

function valid(key,n){
  if(!Number.isFinite(n))return false;
  switch(key){
    case "x":case "y":case "z":return Math.abs(n)<100000;
    case "radius":return n>=4&&n<=96;
    case "brightness":return n>=0&&n<=500;
    case "hue":case "saturation":return Number.isInteger(n)&&n>=0&&n<=255;
    case "type":return n===0||n===1;
    default:return false;
  }
}
const record=o=>o!==null&&typeof o==="object"&&!Array.isArray(o);
export function compileLights(bytes,changes){
  const out=new Uint8Array(bytes), data=new DataView(out.buffer);
  const rows=readLights(out);
  if(!record(changes))throw Error("Ожидались правки света");
  for(const [id,patch] of Object.entries(changes)){
    if(!/^(0|[1-9]\d*)$/.test(id)||!rows[id]||!record(patch))throw Error("Неизвестный источник");
    for(const [key,n] of Object.entries(patch)){
      if(!valid(key,n))throw Error("Недопустимое свойство источника");
      const i=fields.indexOf(key),start=8+28*Number(id);
      if(i<5)data.setFloat32(start+4*i,n,true);
      else out[start+15+i]=n;
    }
  }
  return out;
}
export const range=l=>Math.max(1,Math.min(24,l.radius/4));
export const lumens=l=>Math.round(Math.min(l.brightness*180,90000));
export function tint(l){
  // HSV with value 1, matching Color::hsv in environment.rs.
  const s=1-l.saturation/255,lightness=1-s/2;
  return "hsl("+l.hue*360/256+" "+(s?100:0)+"% "+lightness*100+"%)";
}
