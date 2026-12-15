// The Rounds algorithm and a clock-driven model of a build. Pure: same input, same output.
const DEFAULTS={limit:2,free:-1,wHard:4,wSoft:1,wArea:2,wBal:1,mergeLimit:2,minUsers:1,ifaceEach:0,turns:0,
  wait:15,perTask:0,slots:4,ciLanes:3,start:6,perSize:4,ci:7,red:30,laps:3.2,fix:6.4,ifBase:8,ifPer:1.5,cutoff:8};
const pop=x=>{let c=0;while(x){x&=x-1;c++}return c};
const low=x=>31-Math.clz32(x&-x);
const natural=(a,b)=>{const p=a.match(/\d+|\D+/g)||[],q=b.match(/\d+|\D+/g)||[];for(let i=0;i<p.length&&i<q.length;i++){if(p[i]===q[i])continue;const d=p[i]-q[i];return d||(p[i]<q[i]?-1:1)}return p.length-q.length||(a<b?-1:a>b?1:0)};

function prepEpic(rel,epicId){                       // everything that does not depend on a setting
  // Sorted by id and by name, so the order the planner listed them in cannot change the plan.
  const idx=rel.items.map((it,i)=>i).filter(i=>rel.items[i].epic===epicId).sort((a,b)=>natural(rel.items[a].id,rel.items[b].id));
  const pos=new Map(idx.map((g,l)=>[g,l])), items=idx.map(i=>rel.items[i]);
  const names=[];
  for(const n of [...rel.names].sort((a,b)=>natural(a.name,b.name))){
    if(!pos.has(n.provider))continue;
    let um=0,out=0; for(const u of n.users) pos.has(u)?um|=1<<pos.get(u):out++;
    names.push({name:n.name,p:pos.get(n.provider),pm:1<<pos.get(n.provider),um,out,hard0:n.hard,users:n.users.length});
  }
  const am=new Map(); items.forEach((it,i)=>it.writes.forEach(a=>am.set(a,(am.get(a)||0)|1<<i)));
  const areas=[...am].filter(([,m])=>m&(m-1)).map(([name,m])=>({name,m})).sort((a,b)=>natural(a.name,b.name));
  return {epic:epicId,idx,items,sizes:items.map(i=>i.size),names,areas,n:items.length};
}

function planEpic(E,P){
  const {n,sizes}=E, full=n===31?0x7fffffff:(1<<n)-1;
  const names=E.names.map(x=>({...x,hard:x.hard0||x.users<P.minUsers}));
  const inner=names.filter(x=>x.um), hard=inner.filter(x=>x.hard);
  const pred=new Array(n).fill(0); for(const x of hard)for(let u=x.um;u;u&=u-1)pred[low(u)]|=x.pm;
  const sz=m=>{let s=0;for(;m;m&=m-1)s+=sizes[low(m)];return s};
  const lifted=new Set(), T={refused:null};

  const cost=(L,R,S)=>{
    let c=0;
    for(const x of inner){const a=(x.pm&L&&x.um&R)||(x.pm&R&&x.um&L); if(a) c+=x.hard?P.wHard:lifted.has(x.name)?0:P.wSoft}
    for(const a of E.areas) if(a.m&L&&a.m&R)c+=P.wArea;
    const sl=sz(L); return c+P.wBal*Math.abs(2*sl-S)/S;
  };
  // L must be closed under real waits: whatever an item of L really waits on is in L too.
  const anc=(i,M)=>{let m=1<<i,f=m;while(f){const k=low(f);f&=f-1;const q=pred[k]&M&~m;m|=q;f|=q}return m};
  function bestCut(M){
    const S=sz(M); let best=null;
    const at=L=>{const R=M&~L;if(!L||!R)return;const c=cost(L,R,S);
      if(!best||c<best.c-1e-9||(c<best.c+1e-9&&((L&(M&-M))&&!(best.L&(M&-M))||(!!(L&(M&-M))===!!(best.L&(M&-M))&&L<best.L))))best={c,L,R}};
    const el=[];for(let m=M;m;m&=m-1)el.push(low(m));
    if(el.length<=11){                                 // every legal cut
      const ord=[];let left=M;while(left){let took=0;for(const k of el)if(left&1<<k&&!(pred[k]&left)){ord.push(k);took|=1<<k;left&=~(1<<k)}if(!took)return null}
      (function rec(i,L){if(i===ord.length)return at(L);rec(i+1,L);if(!(pred[ord[i]]&M&~L))rec(i+1,L|1<<ord[i])})(0,0);
    }else for(const s of el){                          // grow a side from each task, cheapest first
      let L=anc(s,M); at(L);
      while(L!==M){let b=null;for(const k of el){if(L>>k&1)continue;const N=L|anc(k,M);if(N===M)continue;const c=cost(N,M&~N,S);if(!b||c<b.c-1e-9)b={c,N}}
        if(!b)break;L=b.N;at(L)}
    }
    return best;
  }

  const nodes=[], owner=new Array(n).fill(null); let edges=[];   // edges: {a,b,kind,name}
  const reach=(a,b)=>{const seen=new Set([a]),st=[a];while(st.length){const x=st.pop();if(x===b)return true;for(const e of edges)if(e.a===x&&!seen.has(e.b)){seen.add(e.b);st.push(e.b)}}return false};
  const behind=a=>{const seen=new Set(),st=[a];while(st.length){const x=st.pop();for(const e of edges)if(e.a===x&&!seen.has(e.b)){seen.add(e.b);st.push(e.b)}}return seen.size};
  const writes=m=>{const s=[];for(const a of E.areas)if(a.m&m)s.push(a.name);return s};
  const merges=[];
  function plan(M,depth){
    const t={mask:M,size:sz(M),depth,items:[]};for(let m=M;m;m&=m-1)t.items.push(low(m));
    const single=!(M&(M-1)), fits=t.size<=P.limit;
    let cut=single?null:bestCut(M);
    if(single||(fits&&!(cut&&cut.c<=P.free+1e-9))||!cut){
      if(!fits){t.over=true;T.refused=T.refused||`"${E.items[t.items[0]].title}" is over the size limit and cannot be cut`}
      const nd={items:t.items,mask:M,size:t.size,atomic:single,merged:false,leaf:t}; nodes.push(nd); t.node=nd; t.items.forEach(i=>owner[i]=nd); t.leaf=true;
      return t;
    }
    const {L,R}=cut; t.cost=cut.c; t.x={hard:[],soft:[],area:[]};
    const softNow=[];
    for(const x of inner){if(!((x.pm&L&&x.um&R)||(x.pm&R&&x.um&L)))continue;
      if(x.hard)t.x.hard.push(x.name);else{if(!lifted.has(x.name)){t.x.soft.push(x.name);lifted.add(x.name)}}}
    for(const a of E.areas)if(a.m&L&&a.m&R)t.x.area.push(a.name);
    const A=plan(L,depth+1),B=plan(R,depth+1); t.kids=[A,B];
    for(const x of hard)if(x.pm&L)for(let u=x.um&R;u;u&=u-1)edges.push({a:owner[x.p],b:owner[low(u)],kind:'wait',name:x.name});
    for(let again=true;again;){again=false;
      const ls=[...new Set(A.items.map(i=>owner[i]))],rs=[...new Set(B.items.map(i=>owner[i]))];
      outer:for(const l of ls)for(const r of rs){
        if(l===r)continue; const sh=E.areas.find(a=>a.m&l.mask&&a.m&r.mask); if(!sh||reach(l,r)||reach(r,l))continue;
        if(l.size+r.size<=P.mergeLimit){
          merges.push({a:l.items.slice(),b:r.items.slice(),area:sh.name});
          l.mask|=r.mask;l.items=l.items.concat(r.items).sort((a,b)=>a-b);l.size+=r.size;l.atomic=l.merged=true;
          r.items.forEach(i=>owner[i]=l);nodes.splice(nodes.indexOf(r),1);
          edges.forEach(e=>{if(e.a===r)e.a=l;if(e.b===r)e.b=l});edges=edges.filter(e=>e.a!==e.b);
        }else{                                         // take turns: the one with more behind it goes first
          const back=P.turns&&behind(r)>behind(l);
          edges.push({a:back?r:l,b:back?l:r,kind:'turn',name:sh.name})}
        again=true;break outer;
      }}
    return t;
  }
  const tree=plan(full,0);
  for(const x of names)if(x.out&&!x.hard)lifted.add(x.name);      // another epic needs the shape
  const ifaces=[];
  for(const x of names)if(lifted.has(x.name)){
    let f=P.ifaceEach?null:ifaces[0]; if(!f){f={iface:true,items:[],names:[],size:0};ifaces.push(f)}
    f.names.push(x.name); x.f=f; const to=new Set([owner[x.p]]);for(let u=x.um;u;u&=u-1)to.add(owner[low(u)]);
    to.forEach(b=>edges.push({a:f,b,kind:'interface',name:x.name}));
  }
  return {E,tree,nodes:[...ifaces,...nodes],edges,names,owner,merges,refused:T.refused,writes};
}

// Joins the plans of one or more epics into one graph, with the waits between epics.
function join(rel,plans){
  const G={nodes:[],edges:[],refused:null}, own=new Map(), nm=new Map();
  plans.forEach(p=>{if(p.refused)G.refused=p.refused;
    p.nodes.forEach(x=>{x.epic=p.E.epic;x.id=G.nodes.length;G.nodes.push(x);if(!x.iface)x.titles=x.items.map(i=>p.E.items[i])});
    p.edges.forEach(e=>G.edges.push({a:e.a.id,b:e.b.id,kind:e.kind,name:e.name}));
    p.E.idx.forEach((g,l)=>own.set(g,p.owner[l])); p.names.forEach(x=>nm.set(x.name,x))});
  if(plans.length>1)for(const n of rel.names){const x=nm.get(n.name);if(!x)continue;
    const src=x.f||own.get(n.provider);for(const u of n.users){const d=own.get(u);if(d&&d.epic!==src.epic)G.edges.push({a:src.id,b:d.id,kind:x.f?'interface':'wait',name:n.name})}}
  return finish(G);
}
function joinRef(rel,epicIds){                        // the 0.6.0 optimiser's plan, same shape
  const G={nodes:[],edges:[],refused:null},own=new Map(),ifc=new Map();
  rel.ref.forEach(r=>{if(!r||!epicIds.includes(r.epic))return;const base=G.nodes.length;
    r.nodes.forEach((x,k)=>{const nd={id:base+k,epic:r.epic,iface:x.iface,items:x.items,names:new Array(x.names).fill(''),size:x.items.reduce((s,i)=>s+rel.items[i].size,0),titles:x.items.map(i=>rel.items[i])};
      G.nodes.push(nd);x.items.forEach(i=>own.set(i,nd));if(x.iface)ifc.set(r.epic,nd)});
    r.edges.forEach(([a,b,n])=>G.edges.push({a:base+a,b:base+b,kind:r.nodes[a].iface?'interface':String(n).startsWith('turn:')?'turn':'wait',name:n}))});
  if(epicIds.length>1)for(const n of rel.names){const p=own.get(n.provider);if(!p)continue;const src=n.hard?p:ifc.get(p.epic)||p;
    for(const u of n.users){const d=own.get(u);if(d&&d.epic!==p.epic)G.edges.push({a:src.id,b:d.id,kind:n.hard?'wait':'interface',name:n.name})}}
  return finish(G);
}
function finish(G){
  const N=G.nodes.length, seen=new Set();
  G.edges=G.edges.filter(e=>{const k=e.a*4096+e.b;if(e.a===e.b||seen.has(k))return false;seen.add(k);return true});
  const pre=Array.from({length:N},()=>[]),suc=Array.from({length:N},()=>[]);
  G.edges.forEach(e=>{pre[e.b].push(e.a);suc[e.a].push(e.b)});
  const deg=pre.map(p=>p.length),q=[];deg.forEach((d,i)=>d||q.push(i));const lv=new Array(N).fill(1);let done=0;
  for(let h=0;h<q.length;h++){const x=q[h];done++;for(const y of suc[x]){lv[y]=Math.max(lv[y],lv[x]+1);if(!--deg[y])q.push(y)}}
  if(done<N)G.refused=G.refused||'tasks of different epics wait on each other in a loop';
  G.pre=pre;G.suc=suc;G.nodes.forEach((x,i)=>x.round=lv[i]);
  G.chain=N?Math.max(...lv):0;G.width=Array.from({length:G.chain},(_,k)=>lv.filter(v=>v===k+1).length);
  G.tasks=G.nodes.filter(x=>!x.iface).length;G.ifaces=N-G.tasks;
  return G;
}

// The clock. Expected values, never random: the same plan always takes the same time.
function simulate(G,P){
  if(G.refused)return null;
  const N=G.nodes.length,left=G.pre.map(p=>p.length),cutp=s=>1-Math.pow(1-P.cutoff/100,s),
    run=G.nodes.map(x=>x.iface?P.ifBase+P.ifPer*x.names.length:(P.start+P.perSize*x.size)*(1+cutp(x.size)));
  const tail=new Array(N).fill(0);[...G.nodes].sort((a,b)=>b.round-a.round).forEach(x=>tail[x.id]=run[x.id]+Math.max(0,...G.suc[x.id].map(s=>tail[s])));
  let t=0,free=P.slots,ciFree=P.ciLanes,busy=0,landed=0,ciRuns=0,fixMin=0,peak=0;
  const ready=[],ev=[],ep=new Map(),ciQ=[],bars=[],jobs=[],slot=[];
  const E=id=>{const e=G.nodes[id].epic;if(!ep.has(e))ep.set(e,{act:0,fin:[],oldest:0});return ep.get(e)};
  const push=(at,k,v)=>ev.push({at,k,v,n:ev.n=(ev.n||0)+1});
  const add=id=>{ready.push(id);E(id).act++};
  for(let i=0;i<N;i++)if(!left[i])add(i);
  const cut=(e)=>{if(!e.fin.length)return;ciQ.push({ids:e.fin,at:t});e.fin=[]};
  const step=()=>{
    ready.sort((a,b)=>tail[b]-tail[a]||a-b);
    while(free&&ready.length){const id=ready.shift();free--;let s=0;while(slot[s])s++;slot[s]=true;bars.push({id,s,a:t,b:t+run[id]});busy+=run[id];push(t+run[id],'ran',{id,s})}
    peak=Math.max(peak,P.slots-free);
    while(ciFree&&ciQ.length){const j=ciQ.shift();ciFree--;
      const w=j.ids.reduce((s,i)=>s+(G.nodes[i].iface?1:G.nodes[i].size),0),p=1-Math.pow(1-P.red/100,w),lap=p*P.laps;
      const c=P.ci*(1+lap),f=P.fix*lap;ciRuns+=1+lap;fixMin+=f;jobs.push({ids:j.ids,a:t,b:t+c,c:t+c+f,p,epic:G.nodes[j.ids[0]].epic});push(t+c,'ci');push(t+c+f,'land',j.ids)}
  };
  step();
  while(ev.length){
    let k=0;for(let i=1;i<ev.length;i++)if(ev[i].at<ev[k].at-1e-9||(Math.abs(ev[i].at-ev[k].at)<1e-9&&ev[i].n<ev[k].n))k=i;
    const n=ev.n,e=ev.splice(k,1)[0];ev.n=n;t=e.at;
    if(e.k==='ran'){free++;slot[e.v.s]=false;const x=E(e.v.id);x.act--;
      if(!x.fin.length){x.oldest=t;if(!P.perTask)push(t+P.wait,'timer',{x,o:t})}
      x.fin.push(e.v.id);if(P.perTask||!x.act)cut(x)}
    else if(e.k==='timer'){if(e.v.x.fin.length&&e.v.x.oldest===e.v.o)cut(e.v.x)}
    else if(e.k==='ci')ciFree++;
    else if(e.k==='land'){for(const id of e.v){landed++;for(const s of G.suc[id])if(!--left[s])add(s)}}
    step();
  }
  const end=jobs.reduce((m,j)=>Math.max(m,j.c),0);
  return {hours:end/60,model:(busy+fixMin)/60,ci:ciRuns,cuts:jobs.length,busy:end?busy/end:0,peak,bars,jobs,landed,end,longest:Math.max(0,...run),big:Math.max(0,...G.nodes.map(x=>x.size)),cutoff:cutp(Math.max(0,...G.nodes.map(x=>x.size)))};
}

const PLAN_KEYS=['limit','free','wHard','wSoft','wArea','wBal','mergeLimit','minUsers','ifaceEach','turns'];
const _prep=new Map(),_plans=new Map();
function build(rel,epicIds,P){
  const key=rel.release+'|'+epicIds+'|'+PLAN_KEYS.map(k=>P[k]);let hit=_plans.get(key);
  if(!hit){if(_plans.size>3000)_plans.clear();_plans.set(key,hit=plan1(rel,epicIds,P))}
  return {...hit,sim:simulate(hit.G,P)};
}
function plan1(rel,epicIds,P){
  const plans=epicIds.map(e=>{const k=rel.release+e;if(!_prep.has(k))_prep.set(k,prepEpic(rel,e));return planEpic(_prep.get(k),P)});
  return {plans,G:join(rel,plans)};
}
if(typeof module!=='undefined')module.exports={DEFAULTS,PLAN_KEYS,build,joinRef,simulate,prepEpic,planEpic,join,pop};
