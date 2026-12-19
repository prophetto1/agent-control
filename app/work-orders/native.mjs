import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { DatabaseSync } from 'node:sqlite';
import { createReadStream, statSync, realpathSync } from 'node:fs';
import { join, basename, isAbsolute, relative, sep } from 'node:path';
import { createInterface } from 'node:readline';
import { homedir } from 'node:os';

const run = promisify(execFile);
const runtime = { windowsHide:true, timeout:18000, maxBuffer:1024*1024 };
const unavailable = () => {throw new Error('Native session unavailable');};
const reader = (path, fn) => {
  const db=new DatabaseSync(path,{readOnly:true,timeout:1000});
  try {return fn(db);} finally {db.close();}
};

function childEnv() {
  return Object.fromEntries(Object.entries(process.env).filter(([name])=>!/^JWC_|^JON_CHUNG_/i.test(name)));
}

async function goalRequest(method,params) {
  // Automatic provenance is explicit. No UI control or native store writes.
  const child=spawn('codex',['app-server'],{windowsHide:true,stdio:['pipe','pipe','ignore'],env:childEnv()});
  const lines=createInterface({input:child.stdout, crlfDelay:Infinity});
  const timer=setTimeout(()=>child.kill(),13000);
  child.stdin.on('error',()=>{});
  child.on('error',()=>lines.close());
  const send=data=>child.stdin.write(JSON.stringify(data)+'\n');
  try {
    send({id:1,method:'initialize',params:{clientInfo:{name:'ac_work_orders',version:'1'},capabilities:{experimentalApi:true}}});
    for await (const line of lines) {
      const m=JSON.parse(line);
      if(m.id===undefined)continue;
      if(m.error)unavailable();
      if(m.id===1) {
        send({method:'initialized',params:{}});
        send({id:2,method,params});
      } else if(m.id===2 && Object.hasOwn(m.result??{},'goal')) return m.result.goal;
    }
    unavailable();
  } finally {
    clearTimeout(timer);lines.close();child.stdin.end();child.kill();
  }
}

async function submitHermes(sessionId,text,nonce,markAttempted) {
  const attachment=await run('hermes',['gateway','attach','--json'],{...runtime,env:childEnv()});
  const {url,protocols}=JSON.parse(attachment.stdout);
  const address=new URL(url);
  if(!['ws:','wss:'].includes(address.protocol) || !['localhost','127.0.0.1','[::1]'].includes(address.hostname)) unavailable();
  return new Promise((resolve,reject)=>{
    const ws=new WebSocket(url,protocols);
    const timer=setTimeout(()=>finish(false),15000);
    let id=0;
    function finish(ok) {
      clearTimeout(timer);ws.onclose=ws.onerror=ws.onmessage=null;ws.close();
      if(ok)resolve();else reject(new Error('Hermes admission not confirmed'));
    }
    const send=(method,params)=>ws.send(JSON.stringify({jsonrpc:'2.0',id:++id,method,params}));
    ws.onclose=ws.onerror=()=>finish(false);
    ws.onmessage=ev=>{
      try {
        const m=JSON.parse(ev.data);
        if(id===0 && m.params?.type==='gateway.ready') return send('client.capabilities',{server_requests:true});
        if(!id || m.id!==id || m.method)return;
        if(m.error || !m.result)return finish(false);
        if(id===1)return send('session.resume',{session_id:sessionId});
        if(id===2) {
          const s=m.result.snapshot ?? m.result;
          if((s.session_id && s.session_id!==sessionId) || s.running || s.pending_approval ||
              s.open_requests?.length || s.queued?.length) return finish(false);
          // After this boundary even an immediate socket error is ambiguous.
          markAttempted();
          return send('prompt.submit',{session_id:sessionId,submission_id:nonce,text});
        }
        finish(!!m.result.admission_id && m.result.ref?.session_id===sessionId);
      } catch {finish(false);}
    };
  });
}

export class WindowsSessions {
  constructor({codexHome=process.env.CODEX_HOME || join(homedir(),'.codex'),
    hermesHome=process.env.HERMES_HOME || join(process.env.LOCALAPPDATA || homedir(),'hermes')}={}) {
    this.codexHome=codexHome;this.hermesDb=join(hermesHome,'state.db');
  }
  rollout(id) {
    const thread=reader(join(this.codexHome,'state_5.sqlite'),db=>
      db.prepare('SELECT rollout_path FROM threads WHERE id=? AND archived=0').get(id));
    if(!thread)unavailable();
    const path=realpathSync.native(thread.rollout_path);
    const child=relative(realpathSync.native(join(this.codexHome,'sessions')),path);
    if(isAbsolute(child)||child.startsWith('..'+sep)||!basename(path).endsWith('-'+id+'.jsonl'))unavailable();
    return path;
  }
  async state(target) {
    const id=target.sessionId;
    try {
      if(target.agentType==='hermes') {
        return reader(this.hermesDb,db=>{
          if(!db.prepare('SELECT 1 FROM sessions WHERE id=? AND archived=0 AND hidden=0').get(id))return 'offline';
          return db.prepare("SELECT 1 FROM session_admissions WHERE target_session_id=? AND status IS NOT 'terminal'").get(id) ||
            db.prepare('SELECT 1 FROM session_turn_leases WHERE conversation_id=? AND expires_at>?').get(id,Date.now()/1000) ? 'busy':'idle';
        });
      }
      const path=this.rollout(id);
      const size=statSync(path).size;
      const lines=createInterface({input:createReadStream(path,{start:Math.max(0,size-4000000)}),crlfDelay:Infinity});
      let boundary=null;
      for await (const line of lines) {
        if(!line.includes('"event_msg"'))continue;
        let e;try {e=JSON.parse(line);} catch {continue;}
        if(e.type==='event_msg' && ['task_started','task_complete','turn_aborted'].includes(e.payload.type))boundary=e.payload.type;
      }
      if(boundary!=='task_complete')return 'busy';
      if(reader(join(this.codexHome,'queue_1.sqlite'),db=>db.prepare('SELECT 1 FROM queued_items WHERE thread_id=?').get(id)))return 'busy';
      const goal=reader(join(this.codexHome,'goals_1.sqlite'),db=>db.prepare('SELECT status,objective FROM thread_goals WHERE thread_id=?').get(id));
      if(goal && !(goal.status==='active' && this.matchingObjective?.(goal.objective)))return 'busy';
      return 'idle';
    } catch {return 'offline';}
  }
  async watermark({agentType,sessionId}) {
    return agentType==='hermes' ? reader(this.hermesDb,db=>db.prepare('SELECT COALESCE(MAX(id),0) AS last FROM messages WHERE session_id=?').get(sessionId).last)
      :statSync(this.rollout(sessionId)).size;
  }
  async notify({agentType,sessionId},text,nonce) {
    let attempted=false;
    try {
      if(agentType==='hermes')return await submitHermes(sessionId,text,nonce,()=>{attempted=true;});
      attempted=true;
      await run('codex',['queue','--thread',sessionId,'--message',text,'--resume'],{...runtime,env:childEnv()});
    } catch(error) {
      const neverSpawned=agentType==='codex' && error.syscall?.startsWith('spawn ') &&
        ['ENOENT','EACCES'].includes(error.code);
      if(!attempted || neverSpawned)
        throw Object.assign(new Error('Native submission unavailable'),{reason:'native_not_submitted'});
      unavailable();
    }
  }
  async proof({agentType,sessionId},text,watermark) {
    if(agentType==='hermes') {
      const row=reader(this.hermesDb,db=>db.prepare(
        "SELECT id FROM messages WHERE session_id=? AND role='user' AND id>? AND content=? ORDER BY id LIMIT 1"
      ).get(sessionId,watermark,text));
      return row ? 'hermes-message-'+row.id : null;
    }
    const path=this.rollout(sessionId);
    if(statSync(path).size<=watermark)return null;
    const lines=createInterface({input:createReadStream(path,{start:watermark}),crlfDelay:Infinity});
    for await (const line of lines) {
      if(!line.includes('"UserMessage"'))continue;
      let e;try {e=JSON.parse(line);} catch {continue;}
      const p=e.payload;
      if(e.type==='event_msg' && p.type==='item_completed' && p.thread_id===sessionId && p.turn_id &&
          p.item?.type==='UserMessage' && p.item.content?.length===1 && p.item.content[0].text===text)
        return 'codex-turn-'+p.turn_id;
    }
    return null;
  }
  async goal(target) {return goalRequest('thread/goal/get',{threadId:target.sessionId});}
  async activate(target,objective) {
    if(await this.goal(target))unavailable();
    return goalRequest('thread/goal/set',{threadId:target.sessionId,objective,status:'active',origin:'automatic'});
  }
}
