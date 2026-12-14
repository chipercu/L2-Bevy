// Fail closed before launching a costly diagnostic compiler on inconsistent BSP inputs.
import {createHash} from 'node:crypto';
import {geometryMatches} from './legacy/bsp-binary.mjs';
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
export function validateBspContents({editable,geometry,reviewed,operations,manifest=null}){
    for(const [name,value] of Object.entries({editable,geometry,reviewed,operations})){
        if(!Buffer.isBuffer(value)||value.length===0)throw Error('Missing or empty BSP member: '+name);
    }
    const report=JSON.parse(editable.toString('utf8'));
    if(!geometryMatches(report,geometry))throw Error('BSP editable/geometry mismatch');
    const count=report.brushes.length;
    if(reviewed.length!==64+count*100||reviewed.toString('ascii',0,4)!=='BSE1'||reviewed.readUInt32LE(60)!==count)throw Error('Invalid BSE1 overlay layout/count');
    if(!reviewed.subarray(4,36).equals(Buffer.from(sha(geometry),'hex')))throw Error('BSE1 geometry digest mismatch');
    if(operations.length!==count)throw Error('CSG operation count mismatch');
    for(let i=0;i<count;i++){
        if(reviewed.readInt32LE(64+i*100)!==report.brushes[i].ref)throw Error('BSE1 brush order mismatch at '+i);
        if(operations[i]>2)throw Error('Unsupported CSG operation at '+i);
    }
    if(manifest!==null){
        if(manifest.experimental!==true||manifest.sourceSha256!==report.sourceSha256)throw Error('BSP manifest source mismatch');
        for(const [name,bytes] of Object.entries({'editable.json':editable,'geometry.bsp1':geometry,'reviewed.bse1':reviewed,'operations.bin':operations})){
            const info=manifest.files?.[name];
            if(info?.bytes!==bytes.length||info?.sha256!==sha(bytes))throw Error('BSP manifest member mismatch: '+name);
        }
    }
    return {brushes:count,geometrySha256:sha(geometry),experimental:manifest?.experimental===true};
}
