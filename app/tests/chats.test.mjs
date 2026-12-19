import test from 'node:test';
import assert from 'node:assert/strict';
import { mergeLog, emptyLog, validPrompt, canSend, groupLines, ChatReader } from '../src/chatState.ts';

const msg = (sequence, text = 'a', turn = 'first') => ({ sequence, turn, event: {kind:'assistant',text} });
const frame = (events, end, gap=false) => ({events,end,gap});
test('incoming chunks group only within a turn and expire on a gap',()=>{
  const log = mergeLog(mergeLog(emptyLog,frame([msg(0)],1)),frame([msg(1,'b'),msg(2,'c','next')],3));
  assert.deepEqual(groupLines(log.lines).map(l=>l.event.text),['ab','c']);
  assert.equal(log.lines[0].event.text,'a');
  const reset=mergeLog(log,frame([msg(20,'now')],21,true));
  assert.equal(reset.truncated,true);
  assert.deepEqual(reset.lines,[msg(20,'now')]);
  assert.throws(()=>mergeLog(log,frame([msg(9)],10)));
  assert.throws(()=>mergeLog(log,frame([],2)));
});
test('client retention is bounded by count and encoded bytes',()=>{
  let log=mergeLog(emptyLog,frame(Array.from({length:1024},(_,i)=>msg(i)),1024));
  log=mergeLog(log,frame([msg(1024)],1025));
  assert.equal(log.lines.length,1024);
  assert.equal(log.truncated,true);
  const large=mergeLog(log,frame([msg(1025,'é'.repeat(65536))],1026));
  assert.equal(large.lines.length,1);
});
test('a live or interrupted turn cannot admit a second send',()=>{
  for(const s of [{active:'abc'},{active:null,interrupted:true},{active:null,closing:true}])assert.equal(canSend(s),false);
  assert.equal(canSend({active:null,interrupted:false,closing:false}),true);
  assert.equal(validPrompt('é'.repeat(8192)),true);
  for(const v of [' ','a\0b','é'.repeat(8193)])assert.equal(validPrompt(v),false);
});
test('switches retire old reads and never allow two polls at once',async()=>{
  const reader=new ChatReader();
  let release;
  const pending=new Promise(r=>{release=r});
  const received=[];
  let inflight=false;
  const first=reader.read(async()=>{inflight=true;return pending},v=>received.push(v));
  await Promise.resolve();
  assert.equal(inflight,true);
  reader.retire();
  let started=false;
  const next=reader.read(async()=>{started=true;return 2},v=>received.push(v));
  await Promise.resolve();
  assert.equal(started,false);
  assert.deepEqual(received,[]);
  release(1);
  await Promise.all([first,next]);
  assert.deepEqual(received,[2]);
});
