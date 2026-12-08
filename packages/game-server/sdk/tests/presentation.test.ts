import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createHash } from 'node:crypto';
import { GameClient, ProtocolError } from '../src/client.ts';
import { presentation } from '../../tools/client-artifacts.ts';
import { PRESENTATION_SCHEMA_SHA256, PRESENTATION_PRODUCER_SHA256 } from '../generated/presentation-identity.ts';
import { ROUTES } from '../generated/routes.ts';
const sha=(bytes:string)=>createHash('sha256').update(bytes).digest('hex');
const artifact=presentation(JSON.parse(fs.readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json',import.meta.url),'utf8')));
function fixture(value=artifact) {
 const bytes=JSON.stringify(value)+'\n'; const digest=sha(bytes);
 return {bytes,descriptor:{presentation_version:1,catalog_sha256:artifact.catalog_sha256,presentation_sha256:digest,presentation_schema_sha256:PRESENTATION_SCHEMA_SHA256,producer_sha256:PRESENTATION_PRODUCER_SHA256,path:`/presentation/${digest}.json`}};
}
const json=(body:string,status=200)=>new Response(body,{status,headers:{'Content-Type':'application/json'}});
test('presentation fetch uses authenticated Rust route then credential-free same-origin pinned artifact',async()=>{
 const f=fixture(); const calls:any[]=[];
 const client=new GameClient({baseURL:'http://127.0.0.1:18741',matchId:'a1',capability:'test-private',fetch:async(url,init)=>{
  calls.push({url,init});return calls.length===1?json(JSON.stringify(f.descriptor)):json(f.bytes);
 }});
 const result=await client.presentation();assert.deepEqual(result.artifact,artifact);assert.deepEqual(result.descriptor,f.descriptor);
 assert.equal(calls[0].url,`http://127.0.0.1:18741${ROUTES.get_presentation.path.replace('{match_id}','a1')}`);
 assert.equal(calls[0].init.headers.Authorization,'Bearer test-private');assert.equal(calls[1].init.headers.Authorization,undefined);
 assert.equal(calls[1].url,`http://127.0.0.1:18741${f.descriptor.path}`);
 for(const {init} of calls){assert.equal(init.credentials,'omit');assert.equal(init.redirect,'error');assert.equal(init.cache,'no-store');}
});
test('artifact digest, strict schema, catalog, duplicate identities and face indices fail closed',async()=>{
 const bad:unknown[]=[];
 const extra=structuredClone(artifact);(extra as any).private_state={};bad.push(extra);
 const catalog=structuredClone(artifact);catalog.catalog_sha256='0'.repeat(64);bad.push(catalog);
 const duplicate=structuredClone(artifact);duplicate.cards.push(duplicate.cards[0]);bad.push(duplicate);
 const face=structuredClone(artifact);face.cards[0].faces[0].face_index=1;bad.push(face);
 const image=structuredClone(artifact);image.cards[0].faces[0].image_url='https://private@evil.invalid/x';bad.push(image);
 for(const value of bad){
  const f=fixture(value as any);let calls=0;
  const client=new GameClient({baseURL:'http://127.0.0.1:18741',matchId:'a1',capability:'test',fetch:async()=>++calls===1?json(JSON.stringify(f.descriptor)):json(f.bytes)});
  await assert.rejects(client.presentation(),ProtocolError);assert.equal(calls,2);
 }
 const f=fixture();let calls=0;const client=new GameClient({baseURL:'http://127.0.0.1:18741',matchId:'a1',capability:'test',fetch:async()=>++calls===1?json(JSON.stringify(f.descriptor)):json(f.bytes+' ')});
 await assert.rejects(client.presentation(),ProtocolError);
});
