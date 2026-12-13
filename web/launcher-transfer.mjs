export function createTransferGate(){
  let paused=true;
  const waiting=new Set();
  return {
    get paused(){return paused;},
    pause(){paused=true;},
    resume(){paused=false;for(const resolve of waiting)resolve();waiting.clear();},
    async wait(){while(paused)await new Promise(resolve=>waiting.add(resolve));}
  };
}
