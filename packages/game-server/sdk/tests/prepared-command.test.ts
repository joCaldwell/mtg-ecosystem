import test from 'node:test';
import assert from 'node:assert/strict';
import { GameClient, ProtocolError, TransportError } from '../src/client.ts';
const envelope=()=>({protocol_version:2,command_id:'a'.repeat(32),expected_revision:'18446744073709551615',command:{kind:'decision' as const,token:'t',answer:{answer:'pick' as const,picks:[[0]]}}});
test('submitExact sends recovered string once and checks identifier; transport loss never retries',async()=>{
 const exact=`\n${JSON.stringify(envelope(),null,1)}\n`;let calls=0;
 const client=new GameClient({baseURL:'http://127.0.0.1:18741',matchId:'a1',capability:'private',fetch:async(_url,init)=>{calls++;assert.equal(init?.body,exact);return Response.json({status:'accepted',command_id:'a'.repeat(32)});}});
 assert.equal((await client.submitExact(exact)).status,'accepted');assert.equal(calls,1);
 await assert.rejects(()=>client.submitExact(exact.replace('"pick"','"unknown"')),ProtocolError);assert.equal(calls,1);
 const lost=new GameClient({baseURL:'http://127.0.0.1:18741',matchId:'a1',capability:'private',fetch:async()=>{calls++;throw new Error('lost');}});
 await assert.rejects(()=>lost.submitExact(exact),TransportError);assert.equal(calls,2);
 const wrong=new GameClient({baseURL:'http://127.0.0.1:18741',matchId:'a1',capability:'private',fetch:async()=>Response.json({status:'accepted',command_id:'b'.repeat(32)})});
 await assert.rejects(()=>wrong.submitExact(exact),ProtocolError);
});
