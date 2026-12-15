const fs=require('fs'),X=require('./engine.js'),D=JSON.parse(fs.readFileSync('data.json'));const ids=r=>r.epics.map(e=>e.id);
const row=(n,f)=>{const v=D.map(f),s=k=>v.reduce((a,b)=>a+b[k],0);console.log(n.padEnd(34),v.map(x=>x.hours.toFixed(1).padStart(5)).join(' '),' sum',s('hours').toFixed(1),'h  ci',s('ci').toFixed(0),' model',s('model').toFixed(0),'h cutoff',(100*Math.max(...v.map(x=>x.cutoff))).toFixed(0)+'%')};
row('0.6.0 plan, CI per task',r=>X.simulate(X.joinRef(r,ids(r)),{...X.DEFAULTS,perTask:1}));row('0.6.0 plan, rounds',r=>X.simulate(X.joinRef(r,ids(r)),X.DEFAULTS));
for(const[l,m]of[[2,2],[2,3],[2,4],[3,3],[4,4]])row(`new, limit ${l} merge ${m}`,r=>X.build(r,ids(r),{...X.DEFAULTS,limit:l,mergeLimit:m}).sim);
for(const s of[4,6,8])row(`new 2/2, slots ${s}`,r=>X.build(r,ids(r),{...X.DEFAULTS,slots:s}).sim);
for(const c of[7,4])row(`new 2/2, ci ${c} min`,r=>X.build(r,ids(r),{...X.DEFAULTS,ci:c}).sim);
// are the gains real or luck? repeat over 200 random cut weights
let sd=7;const rnd=()=>(sd=sd*16807%2147483647)/2147483647;for(const[l,m]of[[2,2],[2,3],[2,4],[4,4]]){const t=[];for(let i=0;i<200;i++){const w={wHard:rnd()*10,wSoft:rnd()*10,wArea:rnd()*10,wBal:rnd()*10};t.push(D.reduce((a,r)=>a+X.build(r,ids(r),{...X.DEFAULTS,...w,limit:l,mergeLimit:m}).sim.hours,0))}t.sort((a,b)=>a-b);console.log(`limit ${l} merge ${m}: sum over 200 cut weights p5 ${t[10].toFixed(1)} p50 ${t[100].toFixed(1)} p95 ${t[190].toFixed(1)}`)}
