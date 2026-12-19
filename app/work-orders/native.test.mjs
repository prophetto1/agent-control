import { test } from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { randomUUID } from 'node:crypto';
import { mkdtempSync, mkdirSync, appendFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { WindowsSessions } from './native.mjs';

function fixture(t) {
  const dir=mkdtempSync(join(tmpdir(),'wo-session-fixture-'));
  const open=[];
  const create=(name,sql)=>{
    const db=new DatabaseSync(join(dir,name));open.push(db);db.exec(sql);return db;
  };
  t.after(()=>{for (const db of open)db.close();rmSync(dir,{recursive:true,force:true});});
  return { dir, create, adapter:new WindowsSessions({codexHome:dir,hermesHome:dir}) };
}
test('simulated Codex history requires a new exact user turn, idle boundary and free queue',async t=>{
  const {dir,create,adapter}=fixture(t);
  const sessionId=randomUUID(),target={agentType:'codex',sessionId};
  mkdirSync(join(dir,'sessions'));
  const path=join(dir,'sessions','rollout-fixture-'+sessionId+'.jsonl');
  const event=p=>appendFileSync(path,JSON.stringify({type:'event_msg',payload:p})+'\n');
  create('state_5.sqlite','CREATE TABLE threads(id,rollout_path,archived)').prepare('INSERT INTO threads VALUES(?,?,0)').run(sessionId,path);
  const queue=create('queue_1.sqlite','CREATE TABLE queued_items(thread_id)');
  const goal=create('goals_1.sqlite','CREATE TABLE thread_goals(thread_id,status,objective)');
  const user={type:'item_completed',thread_id:sessionId,turn_id:'one',item:{type:'UserMessage',content:[{text:'exact'}]}};
  event(user);event({type:'task_complete'});
  assert.equal(await adapter.state(target),'idle');
  const start=await adapter.watermark(target);
  event({type:'task_started'});event({...user,thread_id:randomUUID()});
  event({...user,item:{...user.item,type:'AgentMessage'}});
  assert.equal(await adapter.state(target),'busy');
  assert.equal(await adapter.proof(target,'exact',start),null);
  event({...user,turn_id:'two'});event({type:'task_complete'});
  assert.equal(await adapter.proof(target,'exact',start),'codex-turn-two');
  queue.prepare('INSERT INTO queued_items VALUES(?)').run(sessionId);
  assert.equal(await adapter.state(target),'busy');queue.exec('DELETE FROM queued_items');
  goal.prepare('INSERT INTO thread_goals VALUES(?,?,?)').run(sessionId,'paused','another task');
  assert.equal(await adapter.state(target),'busy');
  assert.equal(await adapter.state({...target,sessionId:randomUUID()}),'offline');
});
test('simulated Hermes admission, other chat or older row is insufficient',async t=>{
  const {create,adapter}=fixture(t);
  const sessionId='local-'+'a'.repeat(64), target={sessionId,agentType:'hermes'};
  const db=create('state.db',`CREATE TABLE sessions(id,archived,hidden);
    CREATE TABLE session_admissions(target_session_id,status);
    CREATE TABLE session_turn_leases(conversation_id,expires_at);
    CREATE TABLE messages(id INTEGER PRIMARY KEY,session_id,role,content)`);
  db.prepare('INSERT INTO sessions VALUES(?,0,0)').run(sessionId);
  assert.equal(await adapter.state(target),'idle');
  db.prepare('INSERT INTO session_admissions VALUES(?,?)').run(sessionId,'unknown');
  assert.equal(await adapter.state(target),'busy');
  db.exec("UPDATE session_admissions SET status='terminal'");
  assert.equal(await adapter.state(target),'idle');
  const add=db.prepare('INSERT INTO messages(session_id,role,content) VALUES(?,?,?)');
  add.run(sessionId,'user','packet');
  const start=await adapter.watermark(target);
  db.prepare('INSERT INTO session_admissions VALUES(?,?)').run(sessionId,'queued');
  assert.equal(await adapter.state(target),'busy');
  add.run(sessionId,'assistant','packet');add.run('someone','user','packet');
  assert.equal(await adapter.proof(target,'packet',start),null);
  add.run(sessionId,'user','packet');
  assert.equal(await adapter.proof(target,'packet',start),'hermes-message-4');
});
