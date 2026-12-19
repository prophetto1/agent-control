import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Bridge, Journal, httpDevice, objective } from './bridge.mjs';

function setup(t, monitoring = false) {
  const dir = mkdtempSync(join(tmpdir(), 'ac-wo-'));
  const db = join(dir, 'inbox.sqlite');
  const cfg = {
    runtimeId:'rt', orderId:'work-order-' + randomUUID(), claimId:'work-order-claim-' + randomUUID(),
    claimFence:1, assignmentGeneration:1, allowNotifications:true, allowGoals:true,
    claimer:{ agentType:'hermes', actorId:'worker-a', sessionId:'local-' + '1'.repeat(64) },
    evaluator:{ agentType:'codex', actorId:'worker-b', sessionId:randomUUID() },
  };
  const h = { handoffId:'work-order-handoff-' + randomUUID(), orderId:cfg.orderId, orderReference:'WO-0001',
    orderVersion:3, claimId:cfg.claimId, claimFence:1, assignmentGeneration:1, transitionKey:'step:1',
    kind:monitoring ? 'start_monitoring' : 'evaluator_assignment', recipientRole:'evaluator', recipientActorId:'worker-b',
    recipientAgentType:'codex', recipientSessionId:cfg.evaluator.sessionId, attempt:1,
    payload:{ orderId:cfg.orderId, ...(monitoring ?
      { approvedPlanRevision:2, executorSessionId:cfg.claimer.sessionId, evaluatorSessionId:cfg.evaluator.sessionId, nextAction:'monitor' } :
      { planRevision:2, planSummary:'never paste this text', claimerSessionId:cfg.claimer.sessionId, nextAction:'review_plan' }) } };
  const receipts = [], sends = [];
  const api = async (path, body) => {
    if (path === 'presence') return {runtimeId:'rt',accepted:true,ttlSeconds:60, sessionCount:2};
    if (path === 'handoffs') {
      assert.deepEqual(body.orderIds,[cfg.orderId]);
      return { leaseId:'ac-lease-'+randomUUID(), expiresAt:new Date(Date.now()+120000).toISOString(), handoffs:[h] };
    }
    receipts.push(body);
    const kind = body.receiptKind;
    if (api.drop === kind) throw new Error('lost response');
    return { recorded:true, stale:!!api.stale, status:kind === 'goal_activated' ? 'received' : kind,
      receiptId:body.receiptId, handoffId:h.handoffId };
  };
  const native = {
    async state(){ return 'idle'; }, async watermark(){ return 100; },
    async notify(target, text){ sends.push({target,text}); },
    async proof(target,text,mark){ const a=sends[0]; return a && a.target.sessionId===target.sessionId && a.text===text && mark===100 ? 'native-turn-1' : null; },
    async goal(){return this.current;},
    async activate(target, value){this.current={threadId:target.sessionId,status:'active',objective:value};},
  };
  let journal;
  const open=()=>{journal?.close(); journal=new Journal(db);return new Bridge(cfg,api,native,journal,{proofTimeout:0});};
  t.after(()=>{journal?.close();rmSync(dir,{force:true,recursive:true});});
  return {cfg,h,receipts,sends,native,api,open,db};
}

test('lost receipt then cold start retains full packet and never injects twice', async t=>{
  const x=setup(t);
  x.api.drop='received';
  await assert.rejects(x.open().tick());
  assert.equal(x.sends.length,1);
  assert.ok(!x.sends[0].text.includes(x.h.payload.planSummary));
  assert.ok(!x.receipts.some(r=>r.receiptKind==='failed'),'a lost receipt reply does not establish a failed notification');
  x.api.drop=null; x.h.attempt++;
  const b=x.open();
  await b.tick();
  assert.equal(x.sends.length,1);
  assert.equal(x.receipts.at(-1).receiptKind,'acknowledged');
  assert.equal(b.journal.read(x.h.handoffId).payload.planSummary,x.h.payload.planSummary);
});
test('role, session, actor, fenced claim, order, generation and stale checks prevent delivery', async t=>{
  const x=setup(t), b=x.open();
  for (const field of ['recipientSessionId','recipientAgentType','recipientActorId','recipientRole','claimId','claimFence','assignmentGeneration','orderId','kind']) {
    const initial=x.h[field];x.h[field]='other';await assert.rejects(b.tick());x.h[field]=initial;
  }
  x.api.stale=true;await assert.rejects(b.tick());assert.equal(x.sends.length,0);
});
test('busy target and disabled live settings refuse active delivery',async t=>{
  const x=setup(t);x.native.state=async()=> 'busy';await x.open().tick();assert.equal(x.sends.length,0);
  x.cfg.allowNotifications=false;assert.throws(()=>x.open());
});
test('queue admission alone is uncertain, later receipt reconciles with no duplicate',async t=>{
  const x=setup(t);const proof=x.native.proof;x.native.proof=async()=>null;
  await assert.rejects(x.open().tick());await assert.rejects(x.open().tick());
  assert.equal(x.sends.length,1);assert.ok(!x.receipts.some(r=>r.receiptKind==='acknowledged'));
  x.native.proof=proof;await x.open().tick();assert.equal(x.sends.length,1);
});
test('only a definite pre-submission failure permits another notification attempt',async t=>{
  const x=setup(t);
  const notify=x.native.notify;
  x.native.notify=async()=>{throw Object.assign(new Error(),{reason:'native_not_submitted'});};
  const first=x.open();
  await assert.rejects(first.tick(),{reason:'native_not_submitted'});
  assert.equal(x.sends.length,0);
  const marker=first.journal.db.prepare('SELECT nonce FROM inbox').get().nonce;
  x.h.attempt++;
  x.native.notify=notify;
  assert.equal(await x.open().tick(),'acknowledged');
  assert.equal(x.sends.length,1);
  assert.ok(x.sends[0].text.includes(marker));
});
test('ambiguous submit error never permits a second notification',async t=>{
  const x=setup(t);
  const notify=x.native.notify;
  x.native.notify=async(...args)=>{await notify(...args); throw new Error('socket closed');};
  await assert.rejects(x.open().tick(),/socket closed/);
  x.h.attempt++;
  x.native.notify=notify;
  assert.equal(await x.open().tick(),'acknowledged');
  assert.equal(x.sends.length,1);
});
test('concurrent claimers permit one native notification',async t=>{
  const x=setup(t);const a=x.open(),other=new Journal(x.db);
  try {await Promise.allSettled([a.tick(),new Bridge(x.cfg,x.api,x.native,other,{proofTimeout:0}).tick()]);}
  finally {other.close();}
  assert.equal(x.sends.length,1);
});
test('monitoring without permission retains a failed packet and never wakes the agent',async t=>{
  const x=setup(t,true);x.cfg.allowGoals=false;
  const b=x.open();
  await assert.rejects(b.tick(),{reason:'goal_permission_required'});
  assert.equal(x.sends.length,0);
  assert.equal(b.journal.read(x.h.handoffId).kind,'start_monitoring');
  assert.deepEqual(x.receipts.map(r=>r.receiptKind),['accepted','failed']);
});
test('monitoring requires exact active native objective before acknowledgement',async t=>{
  const x=setup(t,true);await x.open().tick();
  assert.equal(x.native.current.objective,objective(x.h));
  assert.deepEqual(x.receipts.map(r=>r.receiptKind),['accepted','received','goal_activated','acknowledged']);
  assert.equal(JSON.parse(x.receipts[2].nativeReceipt).approvedPlanRevision,2);
});
test('do not replace another goal, resume a paused one or accept an unconfirmed activation',async t=>{
  const x=setup(t,true);const b=x.open();let calls=0;
  x.native.activate=async()=>{calls++;};
  for(const state of [{status:'active',objective:'other'}, {status:'paused',objective:objective(x.h)}]) {
    x.native.current={...state,threadId:x.cfg.evaluator.sessionId};
    await assert.rejects(b.tick());
  }
  assert.equal(calls,0);x.native.current=null;await assert.rejects(b.tick());
  assert.ok(!x.receipts.some(r=>['acknowledged','goal_activated'].includes(r.receiptKind)));
});
test('a changed packet cannot inherit the previous delivery',async t=>{
  const x=setup(t);await x.open().tick();x.h.payload.planRevision++;
  await assert.rejects(x.open().tick());assert.equal(x.sends.length,1);
});
test('device enforces destination and does not accept redirects',async()=>{
  assert.throws(()=>httpDevice('https://bad.test','secret'));
  await assert.rejects(httpDevice('https://jonwc.info','secret')('../orders',{}));
});
