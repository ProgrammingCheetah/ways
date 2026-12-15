const fs=require('fs'),X=require('./engine.js'),D=JSON.parse(fs.readFileSync('data.json'));let n=0,bad=0;
const ok=(c,m)=>{n++;if(!c){bad++;if(bad<15)console.log('FAIL',m)}};
const sets=[];for(const limit of[2,3,4,6])for(const mergeLimit of[0,2,4])for(const minUsers of[1,2])for(const free of[-1,.5])for(const turns of[0,1])for(const w of[[4,1,2,1],[0,0,0,1],[1,5,0,0]])sets.push({...X.DEFAULTS,limit,mergeLimit,minUsers,free,wHard:w[0],wSoft:w[1],wArea:w[2],wBal:w[3],turns});
const reach=G=>{const r=G.nodes.map(()=>new Set());[...G.nodes].sort((a,b)=>b.round-a.round).forEach(x=>G.suc[x.id].forEach(s=>{r[x.id].add(s);r[s].forEach(q=>r[x.id].add(q))}));return r};
let loops=0,t0=Date.now(),builds=0;
for(const rel of D){for(const P of sets){
  for(const e of rel.epics){const b=X.build(rel,[e.id],P);builds++;const G=b.G,p=b.plans[0],tag=rel.release+' '+e.id+JSON.stringify(P);
    ok(!G.refused,'refused '+tag+G.refused); if(G.refused)continue;
    const all=G.nodes.flatMap(x=>x.items).sort((a,b)=>a-b);ok(all.length===p.E.n&&all.every((v,i)=>v===i),'meaning '+tag);
    const R=reach(G);
    for(const x of G.nodes)if(!x.iface){ok(x.size<=Math.max(P.limit,P.mergeLimit),'limit '+tag)}
    for(const x of G.nodes)for(const y of G.nodes)if(x.id<y.id&&!x.iface&&!y.iface){const s=p.E.areas.some(a=>a.m&x.mask&&a.m&y.mask);if(s)ok(R[x.id].has(y.id)||R[y.id].has(x.id),'unordered same area '+tag)}
    for(const nm of p.names)for(let u=nm.um,i=0;u>>i;i++)if(u>>i&1){const a=p.owner[nm.p],c=p.owner[i];if(a!==c){if(nm.hard)ok(R[a.id].has(c.id),'hard wait '+tag);else ok(nm.f&&R[nm.f.id].has(c.id)&&R[nm.f.id].has(a.id),'iface '+tag)}}
    let inner=0,leaf=0;(function w(t){if(t.kids){inner++;t.kids.forEach(w)}else leaf++})(p.tree);ok(leaf===inner+1,'full binary');
    ok(b.sim.landed===G.nodes.length,'sim lands all '+tag);
    const again=X.build(rel,[e.id],P);ok(Math.abs(again.sim.hours-b.sim.hours)<1e-9&&again.G.chain===G.chain,'deterministic');
  }
  const w=X.build(rel,rel.epics.map(e=>e.id),P);if(w.G.refused)loops++;else ok(w.sim.landed===w.G.nodes.length,'release lands');
}}
// the order the pieces, names and areas are listed in must not change the plan
let seed=11;const rand=()=>(seed=seed*16807%2147483647)/2147483647,mix=a=>{a=[...a];for(let i=a.length-1;i>0;i--){const j=Math.floor(rand()*(i+1));[a[i],a[j]]=[a[j],a[i]]}return a};
const shape=b=>{const id=b.G.nodes.map(x=>x.iface?'I:'+x.names.join():x.titles.map(t=>t.id).sort().join('+'));return id.join('|')+'#'+b.G.edges.map(e=>id[e.a]+'>'+id[e.b]+':'+e.kind+':'+e.name).sort().join('|')};
for(const rel of D)for(let k=0;k<5;k++){const o=k?mix(rel.items.map((_,i)=>i)):rel.items.map((_,i)=>i).reverse(),at=new Map(o.map((g,i)=>[g,i])),
  alt={...rel,release:rel.release+'~'+k,items:o.map(g=>({...rel.items[g],writes:mix(rel.items[g].writes)})),names:mix(rel.names).map(x=>({...x,provider:at.get(x.provider),users:mix(x.users).map(u=>at.get(u))}))};
  for(const P of sets.filter((_,i)=>i%7===0))for(const e of rel.epics)ok(shape(X.build(rel,[e.id],P))===shape(X.build(alt,[e.id],P)),'listing order '+rel.release+' '+e.id)}
console.log(n,'checks',bad,'failed; release plans refused for a loop across epics:',loops,'of',sets.length*D.length,'; ms per epic build',((Date.now()-t0)/builds).toFixed(2));

for(const turns of[0,1])for(const l of[2,4])console.log('turns',turns,'limit',l,D.map(rel=>{const ids=rel.epics.map(e=>e.id),b=X.build(rel,ids,{...X.DEFAULTS,turns,limit:l,mergeLimit:l});return rel.release+' '+b.sim.hours.toFixed(1)+'h r'+b.G.chain}).join('  '));
console.log('0.6.0 in rounds',D.map(rel=>{const g=X.joinRef(rel,rel.epics.map(e=>e.id));return rel.release+' '+X.simulate(g,X.DEFAULTS).hours.toFixed(1)+'h r'+g.chain}).join('  '));
console.log('0.6.0 today    ',D.map(rel=>{const g=X.joinRef(rel,rel.epics.map(e=>e.id));return rel.release+' '+X.simulate(g,{...X.DEFAULTS,perTask:1}).hours.toFixed(1)+'h ci '+X.simulate(g,{...X.DEFAULTS,perTask:1}).ci.toFixed(0)+'->'+X.simulate(g,X.DEFAULTS).ci.toFixed(0)}).join('  '));
// how noisy is the result: 200 settings drawn around the defaults, size limit 2
let sd=7;const rnd=()=>(sd=sd*16807%2147483647)/2147483647,S=D.map(()=>[]);for(let i=0;i<200;i++){const P={...X.DEFAULTS,wHard:Math.round(rnd()*10),wSoft:Math.round(rnd()*10),wArea:Math.round(rnd()*10),wBal:Math.round(rnd()*10)};D.forEach((rel,k)=>S[k].push(X.build(rel,rel.epics.map(e=>e.id),P).sim.hours))}
console.log('200 random cut weights:',D.map((r,k)=>{const v=S[k].sort((a,b)=>a-b);return r.release+' p10 '+v[20].toFixed(1)+' p50 '+v[100].toFixed(1)+' p90 '+v[180].toFixed(1)}).join('  '));
