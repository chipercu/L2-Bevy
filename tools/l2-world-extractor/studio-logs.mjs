// In-memory, bounded session log for every L2 Asset Studio operation.
// Full BSP compiler output is also preserved on disk as compile.log.
const MAX_CHARS=240_000;
const PAGE_CHARS=64_000;
let nextId=1,used=0;
const events=[];
export function recordStudioLog(source,text,phase=''){
    const message=String(text??'');
    if(!message)return;
    for(let i=0;i<message.length;i+=8192){
        const part=message.slice(i,i+8192);
        events.push({id:nextId++,at:new Date().toISOString(),source:String(source),phase:String(phase),text:part});
        used+=part.length;
    }
    while(used>MAX_CHARS&&events.length>1)used-=events.shift().text.length;
}
export function readStudioLogs(after=0){
    if(!Number.isSafeInteger(after)||after<0)throw Error('Invalid log cursor');
    const firstId=events[0]?.id??nextId;
    const entries=[];
    let size=0;
    for(const entry of events){
        if(entry.id<=after)continue;
        if(entries.length&&size+entry.text.length>PAGE_CHARS)break;
        entries.push(entry);size+=entry.text.length;
    }
    return {entries,firstId,lastId:nextId-1,truncated:after>0&&after<firstId-1};
}
