import { readFileSync, statSync } from 'node:fs';
import { isAbsolute, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { Bridge, Journal, httpDevice } from './bridge.mjs';
import { WindowsSessions } from './native.mjs';

const [file, action]=process.argv.slice(2);
const log=data=>console.log(JSON.stringify(data));
async function run() {
  if(!file || !['--check','--start'].includes(action))throw new Error('usage');
  const cfg=JSON.parse(readFileSync(resolve(file),'utf8'));
  if(cfg.origin!=='https://jonwc.info' || !isAbsolute(cfg.journalPath) || !isAbsolute(cfg.tokenFile) ||
     !statSync(cfg.tokenFile).isFile() || statSync(cfg.tokenFile).size>4096)throw new Error('config');
  const api=httpDevice(cfg.origin,readFileSync(cfg.tokenFile,'utf8').trim());
  const native=new WindowsSessions();
  const prefix='Monitor JWC '+cfg.orderId+' assignment '+cfg.assignmentGeneration+', plan ';
  native.matchingObjective=value=>value.startsWith(prefix) && value.includes(', executor '+cfg.claimer.sessionId+'.');
  const journal=new Journal(cfg.journalPath);
  try {
    const bridge=new Bridge(cfg,api,native,journal,{log});
    if(action==='--check') {
      log({event:'local_check',claimer:await native.state(cfg.claimer),evaluator:await native.state(cfg.evaluator)});
      return;
    }
    const cancel=new AbortController();
    for (const signal of ['SIGINT','SIGTERM']) process.once(signal,()=>cancel.abort());
    let retry=5000;
    while(!cancel.signal.aborted) {
      try {
        await bridge.tick();
        retry=5000;
      } catch(error) {
        const reason=error.reason || 'transport_unavailable';
        log({event:'connection',reason});
        if(['invalid_lease','wrong_assignment','wrong_recipient','invalid_role','rejected_presence','unexpected_payload',
          'monitor_target_mismatch','packet_changed','http_401','http_403','http_422','goal_permission_required'].includes(reason)) {
          process.exitCode=1; break;
        }
        retry=Math.min(25000,retry*2);
      }
      await delay(retry,undefined,{signal:cancel.signal}).catch(()=>{});
    }
  } finally {journal.close();}
}
run().catch(()=>{console.error('Check the private configuration, credentials and journal. Use node run.mjs CONFIG --check or --start.');process.exitCode=1;});
