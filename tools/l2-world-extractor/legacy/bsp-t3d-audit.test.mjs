import test from 'node:test';
import assert from 'node:assert/strict';
import {parseLevel,compare,compareWords} from './bsp-t3d-audit.mjs';
import {brushSlots} from './bsp-sheet-evidence.mjs';

test('report omitted tags independently of actor index and explicit CSG_Active', () => {
  const [b] = parseLevel(level);
  const r = brushSlots([{type:'LevelInfo'},{...b,fields:{CsgOper:'CSG_Active'}},b]);
  assert.deepEqual(r.omitted,[{index:2,order:1,name:'Brush1',polygons:1,item:'Sheet'}]);
});

test('compare stored words as unsigned flags and retain counterexamples', () => {
  const rows = [0x80000003,1].map(word => ({ref:7,face:0,word}));
  const r = compareWords(rows,[{ref:7,polygons:[{flags:1}]}],()=>'-2147483646');
  assert.deepEqual(r.changes,{'1 -> 80000003':1});
  assert.deepEqual(r.mismatches,[{ref:7,face:0,combined:0x80000003,word:1}]);
});

const level = `Begin Map
Begin Actor Class=Brush Name=Brush1
 MainScale=(SheerAxis=SHEER_ZX)
 PostScale=(SheerAxis=SHEER_ZX)
 Location=(X=1.000000,Y=2.000000,Z=3.000000)
 PrePivot=(X=1.000000,Z=3.000000)
 Begin Brush Name=Model1
 Begin PolyList
 Begin Polygon Item=Sheet Texture=Test.Plane
 Origin +0.000000,+0.000000,+0.000000
 Normal +0.000000,+0.000000,+1.000000
 TextureU +1.000000,+0.000000,+0.000000
 TextureV +0.000000,+1.000000,+0.000000
 Vertex +0.000000,+0.000000,+0.000000
 Vertex +1.000000,+0.000000,+0.000000
 Vertex +0.000000,+1.000000,+0.000000
 End Polygon
 End PolyList
 End Brush
 Brush=Model'17_22.Model1'
End Actor
End Map`;
const scale = {scale:[1,1,1],shearRate:0,shearAxis:5};
const brush = {ref:1,name:'Brush1',modelRef:2,csgOper:null,
  sourceProperties:{location:[1,2,3],prePivot:[1,0,3],mainScale:scale,postScale:scale,rotation:null},
  polygons:[{flags:0,materialRef:-1,base:[0,0,0],normal:[0,0,1],textureU:[1,0,0],textureV:[0,1,0],
    vertices:[[0,0,0],[1,0,0],[0,1,0]]}]};
function check(text, source=brush) {
  return compare(parseLevel(text),[source],['CSG_Active','CSG_Add'],
    id => id === 2 ? 'Model1' : 'Test.Plane',new Set(),()=>undefined);
}

test('omitted zeros are counted separately from explicit tags', () => {
  const r = check(level);
  assert.deepEqual(r.differences,{});
  assert.equal(r.omittedZeroFlags,1);
  assert.equal(r.omittedZeroAxes,1);
  assert.deepEqual(r.missingCsg,[{ref:1,name:'Brush1',live:false}]);
  assert.equal(r.sheets[0].live,0);
});
test('a missing operation is distinct from active or additive', () => {
  const tagged = level.replace(' MainScale',' CsgOper=CSG_Add\n MainScale');
  assert.equal(check(tagged).differences.CsgOper,1);
  assert.deepEqual(check(tagged,{...brush,csgOper:1}).differences,{});
  assert.equal(check(level,{...brush,csgOper:0}).differences.CsgOper,1);
});
test('reject mismatched coordinates, material and flags', () => {
  const text = level.replace('Y=2.000000,','').replace('Test.Plane','Test.Other Flags=8')
    .replace('Vertex +1.000000','Vertex +1.000001');
  assert.deepEqual(check(text).differences,{Location:1,material:1,flags:1,vertex:1});
});
test('fail on truncated, duplicate or malformed data', () => {
  for (const bad of [level.slice(0,-8),level.replace('End Polygon',''),level.replace('Vertex +0','Vertex NaN'),
    level.replace('End Map','Begin Actor Class=Brush Name=Brush1\nEnd Actor\nEnd Map'),
    level.replace('Y=2','X=2')]) assert.throws(()=>check(bad));
});
