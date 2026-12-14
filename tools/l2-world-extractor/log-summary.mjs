// Concise owner-facing summary. Does not modify or erase the full diagnostic log.
const interesting=/\b(?:ERROR|FAIL(?:ED|URE)?|WARNING|PRECISION LOSS|F32 COLLISION PRECISION|F32 ORIENTATION|REBUILT BOUNDARY|V21 TOPOLOGY|OCCUPANCY MISMATCH|OCCUPANCY FACE AUDIT|DIAGNOSTIC CHUNK PACKAGE WRITTEN|DIAGNOSTIC PACKAGE READY|CANONICAL COLLISION CANDIDATE|VISUAL PREVIEW|STRICT COMPILER PASS|EXPLICIT REVIEWED CAP|REVIEWED BRUSH78|VALIDATED \d+ BRUSHES|PREPARED \d+ EXPERIMENTAL BRUSHES)\b/i;
export function importantLog(text,maxLines=120){
 if(typeof text!=='string')throw Error('Log must be text');
 if(!Number.isInteger(maxLines)||maxLines<1||maxLines>1000)throw Error('Invalid summary limit');
 const matches=text.split(/\r?\n/).filter(line=>interesting.test(line)).map(line=>line.slice(0,600));
 if(!matches.length)return 'Нет предупреждений или итоговых сообщений. Полный журнал доступен в Studio.';
 const clipped=matches.length>maxLines;
 return (clipped?'[Показаны последние '+maxLines+' из '+matches.length+' важных строк]\n':'')+matches.slice(-maxLines).join('\n');
}
