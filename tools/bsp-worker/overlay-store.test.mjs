import test from 'node:test';
import assert from 'node:assert/strict';
import {verifyOverlay} from './overlay-store.mjs';
test('source identity and bounded overlay',async()=>{
 const geometry=new Uint8Array([1,2,3]);
 const overlay=new Uint8Array(64);
 overlay.set(new TextEncoder().encode('BSE1'));
 overlay.set(new Uint8Array(await crypto.subtle.digest('SHA-256',geometry)),4);
 assert.equal((await verifyOverlay(geometry,overlay)).length,64);
 await assert.rejects(verifyOverlay(new Uint8Array([2]),overlay),/digest/);
 await assert.rejects(verifyOverlay(geometry,overlay.subarray(0,63)));
 overlay[60]=1;
 await assert.rejects(verifyOverlay(geometry,overlay),/size/);
});
