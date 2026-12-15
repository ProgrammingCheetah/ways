const $=s=>document.querySelector(s),esc=s=>String(s).replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));
const h1=x=>x.toFixed(1),int=x=>String(Math.round(x)),R=(a,b,s)=>{const o=[];for(let v=a;v<=b+1e-9;v+=s)o.push(+v.toFixed(3));return o};
const PARAMS=[
 {g:'IsAtomic',k:'limit',t:'Size limit',r:[2,8,1],n:'A task this size or smaller is not cut. S is 1, M is 2.'},
 {k:'free',t:'Cut a task that fits when the cut costs at most',r:[-.5,5,.5],f:v=>v<0?'never':v,n:'Higher splits unrelated work apart.'},
 {g:'Decompose: what a cut costs',k:'wHard',t:'A name without a signature crosses',r:[0,10,1]},
 {k:'wSoft',t:'A name with a signature crosses',r:[0,10,1]},{k:'wArea',t:'Both sides write one area',r:[0,10,1]},{k:'wBal',t:'Uneven halves',r:[0,10,1]},
 {g:'Dependency',k:'minUsers',t:'Make an interface when this many tasks need the name',r:[1,6,1],n:'Below it, they wait on the real work.'},
 {k:'ifaceEach',t:'Interface tasks',r:[0,1,1],f:v=>v?'one per name':'one per epic'},
 {g:'Merge',k:'mergeLimit',t:'Merge up to size',r:[1,8,1],f:v=>v<2?'never':v,n:'Above it, the two take turns.'},
 {k:'turns',t:'First to go when they take turns',r:[0,1,1],f:v=>v?'more tasks behind it':'left of the cut'},
 {g:'Rounds',k:'wait',t:'A finished task waits at most',r:[0,60,5],f:v=>v+' min'},
 {k:'perTask',t:'CI checks the work',r:[0,1,1],f:v=>v?'once per task':'once per round'},
 {g:'The build (measured)',k:'slots',t:'Slots',r:[1,12,1],b:1},{k:'ciLanes',t:'CI runs at the same time',r:[1,6,1],b:1},{k:'start',t:'Minutes to start a task',r:[0,15,1],b:1},{k:'perSize',t:'Minutes per size unit',r:[1,10,1],b:1},
 {k:'ci',t:'Minutes of one CI run',r:[1,40,1],b:1},{k:'red',t:'Chance of red, per size unit',r:[0,60,5],f:v=>v+'%',b:1},{k:'laps',t:'Fix runs once red',r:[0,5,.2],b:1},{k:'fix',t:'Minutes of one fix',r:[1,20,.6],b:1},
 {k:'cutoff',t:'Runs cut off at 30 min, per size unit',r:[0,30,2],f:v=>v+'%',b:1},{k:'ifPer',t:'Minutes per interface name (a guess)',r:[0,8,.5],b:1}];
PARAMS.forEach(p=>{p.f=p.f||(v=>v);p.v=R(...p.r);p.s=p.t});const BY=Object.fromEntries(PARAMS.map(p=>[p.k,p]));
DEFAULTS.free=-.5;
const METRICS={hours:['Build hours',s=>s.sim.hours,h1],model:['Model hours',s=>s.sim.model,h1],rounds:['Rounds (longest chain)',s=>s.G.chain,int],tasks:['Tasks',s=>s.G.tasks,int],ci:['CI runs',s=>s.sim.ci,int]};
let P={...DEFAULTS},pinned=null,focus='limit',job=0,cur=null;
const tip=$('#tip');function show(e,h){tip.innerHTML=h;tip.style.display='block';const w=tip.offsetWidth,q=tip.offsetHeight;tip.style.left=Math.max(6,Math.min(e.clientX+14,innerWidth-w-8))+'px';tip.style.top=Math.max(6,Math.min(e.clientY+14,innerHeight-q-8))+'px'}const hide=()=>tip.style.display='none';

$('#params').innerHTML=PARAMS.map(p=>`${p.g?`<h3>${p.g}</h3>`:''}<div class="p" data-k="${p.k}"><label for="i-${p.k}"><span>${p.t}</span><output></output></label><input type="range" id="i-${p.k}" min="${p.r[0]}" max="${p.r[1]}" step="${p.r[2]}">${p.n?`<small>${p.n}</small>`:''}</div>`).join('');
$('#plan').innerHTML=DATA.map((r,i)=>`<optgroup label="${r.release}"><option value="${i}|all">${r.release}, the whole release (${r.items.length} tasks)</option>${r.epics.map(e=>`<option value="${i}|${e.id}">#${e.id} ${esc(e.title.slice(0,64))} (${r.items.filter(t=>t.epic===e.id).length})</option>`).join('')}</optgroup>`).join('');
$('#plan').value='3|2700';$('#metric').innerHTML=Object.entries(METRICS).map(([k,m])=>`<option value="${k}">${m[0]}</option>`).join('');
const opts=PARAMS.map(p=>`<option value="${p.k}">${p.t}</option>`).join('');$('#hx').innerHTML=$('#hy').innerHTML=opts;$('#hx').value='limit';$('#hy').value='mergeLimit';
const cmpOpts=()=>{const v=$('#cmp').value||'rounds';$('#cmp').innerHTML=`<option value="rounds">0.6.0's plan, built in rounds</option><option value="today">0.6.0's plan, CI per task (today)</option>${pinned?'<option value="pin">your pinned values</option>':''}`;$('#cmp').value=v};cmpOpts();
const sel=()=>{const[i,e]=$('#plan').value.split('|'),rel=DATA[+i];return{rel,ids:e==='all'?rel.epics.map(x=>x.id):[+e]}};
const refG=new Map(),ref=(rel,ids,P)=>{const k=rel.release+ids;if(!refG.has(k))refG.set(k,joinRef(rel,ids));const G=refG.get(k);return{G,sim:simulate(G,P)}};
const other=(rel,ids)=>{const c=$('#cmp').value;return c==='pin'&&pinned?build(rel,ids,pinned):ref(rel,ids,{...P,perTask:c==='today'?1:0})};

function tiles(s,o){
  const T=[['Build time',x=>x.sim.hours,v=>h1(v)+' h'],['Rounds',x=>x.G.chain,int],['Tasks',x=>x.G.tasks,int],['Slots busy',x=>x.sim.busy,v=>h1(v)+' of '+P.slots,1],['CI runs',x=>x.sim.ci,int],['Model time',x=>x.sim.model,v=>h1(v)+' h'],['Largest task cut off',x=>x.sim.cutoff*100,v=>int(v)+'%']];
  $('#tiles').innerHTML=T.map(([n,g,f,up])=>{const a=g(s),b=o.sim?g(o):null,d=b==null?0:a-b,same=b==null||f(a)===f(b),good=!same&&(up?d>0:d<0);return`<div class="tile"><span>${n}</span><b>${f(a)}</b><span class="d ${good?'up':''}">${b==null?'':same?'the same':(d<0?'▼ ':'▲ ')+'from '+f(b)}</span></div>`}).join('');
}
const C={interface:'var(--s1)',wait:'var(--s2)',turn:'var(--s3)'},short=(t,n)=>t.length>n?t.slice(0,n-1).trimEnd()+'…':t;

function drawTree(s){
  const rh=19,dx=24,top=8;let y=top,out='',arcs='';const W=Math.max(640,$('#tree').clientWidth-16);
  for(const p of s.plans){
    if(s.plans.length>1){const e=sel().rel.epics.find(x=>x.id===p.E.epic);out+=`<text x="4" y="${y+13}" font-weight="650">#${e.id} ${esc(short(e.title,90))}</text>`;y+=26}
    let depth=0;(function d(t){depth=Math.max(depth,t.depth);t.kids&&t.kids.forEach(d)})(p.tree);const lx=14+(depth)*dx+16,at=new Map();let L='',D='',B='';
    (function place(t){if(t.kids){t.kids.forEach(place);t.y=(t.kids[0].y+t.kids[1].y)/2}else{t.y0=y;y+=t.items.length*rh+7;t.y=(t.y0+y-7)/2;t.x0=lx;at.set(t.items[0],t)}})(p.tree);
    (function draw(t){const x=14+t.depth*dx;if(t.kids){for(const k of t.kids){const kx=k.kids?14+k.depth*dx:lx;L+=`<path d="M${x},${t.y}V${k.y}H${kx}" fill="none" stroke="var(--axis)"/>`;draw(k)}
        const ks=[['soft','--s1'],['hard','--s2'],['area','--s3']].filter(([q])=>t.x[q].length);
        D+=`<g class="cutd" data-c='${esc(JSON.stringify({c:t.cost,x:t.x,n:t.items.length}))}'><rect x="${x-9}" y="${t.y-9}" width="18" height="18" fill="transparent"/>${ks.length?ks.map(([,c],i)=>`<circle cx="${x+(i-(ks.length-1)/2)*7}" cy="${t.y}" r="4.5" fill="var(${c})" stroke="var(--surface)" stroke-width="1.5"/>`).join(''):`<circle cx="${x}" cy="${t.y}" r="4" fill="var(--surface)" stroke="var(--axis)" stroke-width="1.5"/>`}</g>`}
      else{const nd=p.owner[t.items[0]],hh=t.items.length*rh+2;B+=`<g class="nd" data-id="${nd.id}"><rect x="${lx}" y="${t.y0-1}" width="${W-lx-70}" height="${hh}" rx="4" fill="var(--wash)" stroke="${t.over?'var(--warn)':'var(--ring)'}"/><text class="m" x="${lx+7}" y="${t.y+4}">R${nd.round}</text>${t.items.map((i,k)=>`<text x="${lx+34}" y="${t.y0+k*rh+14}">${esc(short(p.E.items[i].title,Math.floor((W-lx-150)/6.4)))}</text>`).join('')}<text class="m" x="${W-78}" y="${t.y+4}" text-anchor="end">size ${t.size}</text></g>`}})(p.tree);
    const leafOf=i=>{let f;(function w(t){if(t.kids)t.kids.forEach(w);else if(t.items.includes(i))f=t})(p.tree);return f};
    p.merges.forEach(m=>{const a=leafOf(m.a[0]),b=leafOf(m.b[0]),x=W-70,q=Math.min(54,16+Math.abs(a.y-b.y)/6);arcs+=`<path class="mg" data-a="${esc(m.area)}" d="M${x},${a.y}C${x+q},${a.y} ${x+q},${b.y} ${x},${b.y}" fill="none" stroke="var(--s3)" stroke-width="2"/>`});
    out+=L+B+D;y+=10;
  }
  $('#tree').innerHTML=`<svg width="${W}" height="${y}" role="img" aria-label="Tree of cuts">${out}${arcs}</svg>`;
}
function drawGraph(G){
  const cw=214,w=172,rh=26,cols=Array.from({length:G.chain},()=>[]);G.nodes.forEach(n=>cols[n.round-1].push(n));
  cols.forEach((c,k)=>{if(k)c.sort((a,b)=>{const m=n=>G.pre[n.id].reduce((s,i)=>s+G.nodes[i].gy,0)/(G.pre[n.id].length||1);return m(a)-m(b)||a.id-b.id});c.forEach((n,i)=>{n.gx=8+k*cw;n.gy=30+i*rh})});
  const H=40+Math.max(...cols.map(c=>c.length),1)*rh,W=8+G.chain*cw;
  const eg=G.edges.map(e=>{const a=G.nodes[e.a],b=G.nodes[e.b],x1=a.gx+w,x2=b.gx,y1=a.gy+10,y2=b.gy+10,m=Math.max(18,(x2-x1)/2);return`<path class="eg" data-a="${e.a}" data-b="${e.b}" d="M${x1},${y1}C${x1+m},${y1} ${x2-m},${y2} ${x2},${y2}" fill="none" stroke="${C[e.kind]}" stroke-width="1.5" opacity="${e.kind==='interface'?.45:.85}"/>`}).join('');
  $('#graph').innerHTML=`<svg width="${W}" height="${H}" role="img" aria-label="Tasks by round">${cols.map((c,k)=>`<text class="m" x="${8+k*cw}" y="16">Round ${k+1}: ${c.length}</text>`).join('')}${eg}${G.nodes.map(n=>`<g class="nd" data-id="${n.id}"><rect x="${n.gx}" y="${n.gy}" width="${w}" height="20" rx="4" fill="${n.iface?'var(--s1)':'var(--surface)'}" stroke="${n.iface?'var(--s1)':'var(--axis)'}"/><text x="${n.gx+7}" y="${n.gy+14}" ${n.iface?'style="fill:#fff"':''} font-size="11">${esc(n.iface?`interfaces (${n.names.length})`:short(n.titles[0].id,n.titles.length>1?20:25)+(n.titles.length>1?` +${n.titles.length-1}`:''))}</text></g>`).join('')}</svg>`;
}
function drawClock(s){
  const S=s.sim,W=Math.max(640,$('#clock').clientWidth-16),l=52,sc=t=>l+t/(S.end||1)*(W-l-12),rh=19,lanes=[];
  S.jobs.forEach(j=>{let k=0;while(lanes[k]>j.a+1e-9)k++;lanes[k]=j.c;j.l=k});const H=(P.slots+lanes.length)*rh+40;
  const step=[10,30,60,120,240,480].find(x=>S.end/x<=11)||960;let o='';
  for(let t=0;t<=S.end;t+=step)o+=`<line x1="${sc(t)}" x2="${sc(t)}" y1="4" y2="${H-22}" stroke="var(--grid)"/><text class="m" x="${sc(t)}" y="${H-7}" text-anchor="middle">${step<60?t+' min':t/60+' h'}</text>`;
  for(let i=0;i<P.slots;i++)o+=`<text class="m" x="0" y="${i*rh+18}">slot ${i+1}</text>`;for(let i=0;i<lanes.length;i++)o+=`<text class="m" x="0" y="${(P.slots+i)*rh+26}">${i?'':'CI'}</text>`;
  S.bars.forEach(b=>o+=`<rect class="nd" data-id="${b.id}" x="${sc(b.a)+1}" y="${b.s*rh+7}" width="${Math.max(2,sc(b.b)-sc(b.a)-2)}" height="13" rx="3" fill="var(--s1)"/>`);
  S.jobs.forEach((j,i)=>{const y=(P.slots+j.l)*rh+15;o+=`<g class="jb" data-j="${i}"><rect x="${sc(j.a)+1}" y="${y}" width="${Math.max(2,sc(j.b)-sc(j.a)-2)}" height="13" rx="3" fill="var(--ci)"/>${j.c-j.b>.1?`<rect x="${sc(j.b)+1}" y="${y}" width="${Math.max(1,sc(j.c)-sc(j.b)-2)}" height="13" rx="3" fill="var(--s2)"/>`:''}</g>`});
  $('#clock').innerHTML=`<svg width="${W}" height="${H}" role="img" aria-label="Timeline of the build">${o}</svg>`;
}
const val=(rel,ids,Q)=>{const s=build(rel,ids,Q);return s.sim?METRICS[$('#metric').value][1](s):null};
const idle=()=>new Promise(r=>setTimeout(r));
async function sweeps(){
  const me=++job,{rel,ids}=sel(),M=METRICS[$('#metric').value],rows=[];$('#busy').textContent='Working out the charts…';let t=performance.now();const pause=async()=>{if(performance.now()-t>30){await idle();t=performance.now()}return me===job};
  drawLine(rel,ids,M);
  for(const p of PARAMS){const vs=p.v.length>9?p.v.filter((_,i)=>i%Math.ceil(p.v.length/9)===0||i===p.v.length-1):p.v,o=[];for(const v of vs){o.push([v,val(rel,ids,{...P,[p.k]:v})]);if(!await pause())return}const g=o.filter(x=>x[1]!=null);if(!g.length)continue;const lo=g.reduce((a,b)=>b[1]<a[1]?b:a),hi=g.reduce((a,b)=>b[1]>a[1]?b:a);rows.push({p,lo,hi})}
  drawTornado(rows,val(rel,ids,P),M);
  const X=BY[$('#hx').value],Y=BY[$('#hy').value],thin=p=>p.v.length>13?p.v.filter((_,i)=>i%Math.ceil(p.v.length/13)===0):p.v,cells=[];
  for(const y of thin(Y))for(const x of thin(X)){cells.push({x,y,v:val(rel,ids,{...P,[Y.k]:y,[X.k]:x})});if(!await pause())return}
  drawHeat(cells,X,Y,thin(X),thin(Y),M);$('#busy').textContent='';
}
function drawTornado(rows,now,M){
  rows.sort((a,b)=>(b.hi[1]-b.lo[1])-(a.hi[1]-a.lo[1]));const W=Math.max(400,$('#tornado').clientWidth),l=232,rh=23,lo=Math.min(...rows.map(r=>r.lo[1])),hi=Math.max(...rows.map(r=>r.hi[1])),x=v=>l+(v-lo)/((hi-lo)||1)*(W-l-30),H=rows.length*rh+24;
  $('#tornado').innerHTML=`<svg width="${W}" height="${H}" role="img" aria-label="Sensitivity by value"><line x1="${x(now)}" x2="${x(now)}" y1="0" y2="${H-18}" stroke="var(--ink)"/>${rows.map((r,i)=>{const a=x(r.lo[1]),b=x(r.hi[1]),flat=b-a<1.5;return`<g class="hit tr" data-k="${r.p.k}" data-h="${esc(`<b>${esc(r.p.t)}</b>${flat?'No effect on this plan':`Lowest ${M[2](r.lo[1])} at ${r.p.f(r.lo[0])}<br>Highest ${M[2](r.hi[1])} at ${r.p.f(r.hi[0])}`}`)}"><rect x="0" y="${i*rh}" width="${W}" height="${rh}" fill="${r.p.k===focus?'var(--wash)':'transparent'}"/><text x="4" y="${i*rh+15}" ${flat?'class="m"':''}>${esc(short(r.p.t,36))}</text>${flat?`<text class="m" x="${l}" y="${i*rh+15}">no effect</text>`:`<rect x="${a}" y="${i*rh+6}" width="${b-a}" height="11" rx="3" fill="${r.p.b?'var(--ci)':'var(--s1)'}"/>`}</g>`}).join('')}<text class="m" x="${l}" y="${H-4}">${M[2](lo)}</text><text class="m" x="${W-30}" y="${H-4}" text-anchor="end">${M[2](hi)}</text><text class="m" x="${Math.min(W-100,Math.max(l+60,x(now)))}" y="${H-4}" text-anchor="middle">now ${M[2](now)}</text></svg>`;
}
function drawLine(rel,ids,M){
  const p=BY[focus],a=p.v.map(v=>({v,y:val(rel,ids,{...P,[p.k]:v}),r:M[1](ref(rel,ids,{...P,[p.k]:v}))}));$('#lineT').textContent=`${M[0]} by: ${p.t.toLowerCase()}`;
  const W=Math.max(400,$('#line').clientWidth),H=300,l=44,b=34,ys=a.flatMap(d=>[d.y,d.r]).filter(v=>v!=null),hi=Math.max(...ys)*1.08||1,x=i=>l+(a.length<2?0:i/(a.length-1))*(W-l-20),y=v=>H-b-v/hi*(H-b-14);
  const st=[.5,1,2,5,10,20,50,100,200].find(s=>hi/s<=6)||500;let g='';for(let t=0;t<=hi;t+=st)g+=`<line x1="${l}" x2="${W-20}" y1="${y(t)}" y2="${y(t)}" stroke="var(--grid)"/><text class="m" x="${l-8}" y="${y(t)+4}" text-anchor="end">${t}</text>`;
  const every=Math.ceil(a.length/(p.k==='ifaceEach'||p.k==='perTask'?2:9)),path=k=>a.map((d,i)=>(i?'L':'M')+x(i)+','+y(d[k])).join(''),c=p.v.reduce((q,v,i)=>Math.abs(v-P[p.k])<Math.abs(p.v[q]-P[p.k])?i:q,0);
  $('#line').innerHTML=`<svg width="${W}" height="${H}" role="img" aria-label="Line chart">${g}${a.map((d,i)=>i%every?'':`<text class="m" x="${x(i)}" y="${H-12}" text-anchor="${i===a.length-1&&a.length<3?'end':i?'middle':'start'}">${p.f(d.v)}</text>`).join('')}<path d="${path('r')}" fill="none" stroke="var(--s2)" stroke-width="2"/><path d="${path('y')}" fill="none" stroke="var(--s1)" stroke-width="2"/><circle cx="${x(c)}" cy="${y(a[c].y)}" r="5" fill="var(--s1)" stroke="var(--surface)" stroke-width="2"/><line id="xh" y1="10" y2="${H-b}" stroke="var(--axis)" visibility="hidden"/><rect id="hitL" x="${l-10}" y="0" width="${W-l}" height="${H}" fill="transparent"/></svg>`;
  const hl=$('#hitL');hl.onmousemove=e=>{const r=hl.ownerSVGElement.getBoundingClientRect(),i=Math.max(0,Math.min(a.length-1,Math.round((e.clientX-r.left-l)/(W-l-20)*(a.length-1)))),q=$('#xh');q.setAttribute('x1',x(i));q.setAttribute('x2',x(i));q.setAttribute('visibility','visible');show(e,`<b>${esc(p.t)}: ${p.f(a[i].v)}</b>These values: ${M[2](a[i].y)}<br>0.6.0's plan: ${M[2](a[i].r)}`)};hl.onmouseleave=()=>{hide();$('#xh').setAttribute('visibility','hidden')};hl.onclick=e=>{const r=hl.ownerSVGElement.getBoundingClientRect(),i=Math.max(0,Math.min(a.length-1,Math.round((e.clientX-r.left-l)/(W-l-20)*(a.length-1))));P[p.k]=a[i].v;update()};
}
function drawHeat(cells,X,Y,xs,ys,M){
  const ok=cells.filter(c=>c.v!=null),lo=Math.min(...ok.map(c=>c.v)),hi=Math.max(...ok.map(c=>c.v)),cw=Math.max(46,Math.min(72,($('#heat').clientWidth-130)/xs.length)),ch=28,l=120,best=ok.find(c=>c.v===lo),near=(v,a)=>a.reduce((q,z)=>Math.abs(z-v)<Math.abs(q-v)?z:q,a[0]),cx=near(P[X.k],xs),cy=near(P[Y.k],ys);
  const ring=(c,w)=>`<rect x="${l+xs.indexOf(c.x)*cw+2}" y="${ys.indexOf(c.y)*ch+24}" width="${cw-4}" height="${ch-4}" rx="3" fill="none" stroke="var(--ink)" stroke-width="${w}" pointer-events="none"/>`;
  $('#heat').innerHTML=`<svg width="${l+xs.length*cw+10}" height="${ys.length*ch+50}" role="img" aria-label="Heatmap"><text class="m" x="0" y="14">${esc(short(Y.t,22))}</text>${ys.map((v,i)=>`<text class="m" x="${l-10}" y="${i*ch+41}" text-anchor="end">${Y.f(v)}</text>`).join('')}${cells.map(c=>{const t=c.v==null?0:(c.v-lo)/((hi-lo)||1);return`<g class="hit ht" data-x="${c.x}" data-y="${c.y}" data-h="${esc(`<b>${c.v==null?'Refused':M[2](c.v)+' '+M[0].toLowerCase()}</b>${esc(X.t)}: ${X.f(c.x)}<br>${esc(Y.t)}: ${Y.f(c.y)}`)}"><rect x="${l+xs.indexOf(c.x)*cw+1}" y="${ys.indexOf(c.y)*ch+23}" width="${cw-2}" height="${ch-2}" rx="3" style="fill:color-mix(in oklab,var(--h1) ${Math.round(t*100)}%,var(--h0))"/><text x="${l+xs.indexOf(c.x)*cw+cw/2}" y="${ys.indexOf(c.y)*ch+40}" text-anchor="middle" style="fill:${t>.5?'var(--surface)':'var(--ink)'}">${c.v==null?'–':M[2](c.v)}</text></g>`}).join('')}${best?ring(best,3):''}${ring({x:cx,y:cy},1.2)}${xs.map((v,i)=>`<text class="m" x="${l+i*cw+cw/2}" y="${ys.length*ch+40}" text-anchor="middle">${X.f(v)}</text>`).join('')}</svg><p class="sub">Across: ${esc(X.t.toLowerCase())}. Darker means ${matchMedia('(prefers-color-scheme:dark)').matches?'lower':'higher'}.</p>`;
}
function update(){
  PARAMS.forEach(p=>{const el=$(`.p[data-k=${p.k}]`);el.querySelector('input').value=P[p.k];el.querySelector('output').textContent=p.f(P[p.k]);el.classList.toggle('changed',Math.abs(P[p.k]-DEFAULTS[p.k])>1e-9)});
  const {rel,ids}=sel(),s=build(rel,ids,P);cur=s;
  if(!s.sim){$('#refuse').innerHTML=`<div class="card refuse">⚠ Refused: ${esc(s.G.refused)}.</div>`;return}
  $('#refuse').innerHTML='';tiles(s,other(rel,ids));drawTree(s);drawGraph(s.G);drawClock(s);clearTimeout(update.t);update.t=setTimeout(sweeps,140);
}
const ALG=PARAMS.filter(p=>!p.b&&p.k!=='perTask');
$('#find').onclick=async()=>{
  const b=$('#find'),on=$('#on').value,price=+$('#price').value,guard=+$('#guard').value/100;b.disabled=true;job++;
  const whole=r=>[r,r.epics.map(e=>e.id)],sets=on==='this'?[[sel().rel,sel().ids]]:on==='train'?DATA.slice(0,3).map(whole):DATA.map(whole),test=on==='train'?[whole(DATA[3])]:[];
  const score=Q=>{let t=0;for(const[r,i]of sets){const s=build(r,i,Q);if(!s.sim||s.sim.cutoff>guard+1e-9)return 1e9;t+=s.sim.hours+price*s.sim.model}return t};
  let Q={...P,limit:2,mergeLimit:Math.min(2,P.mergeLimit)},best=score(Q),n=1,moved=true,pass=0,t=performance.now();if(score(P)<best){Q={...P};best=score(P)}
  while(moved&&pass<6){moved=false;pass++;for(const p of ALG){for(const v of p.v){if(v===Q[p.k])continue;const c={...Q,[p.k]:v},z=score(c);n++;if(z<best-1e-6){best=z;Q=c;moved=true}if(performance.now()-t>40){$('#best').innerHTML=`<p class="sub">Pass ${pass}: ${n} tries, score ${best.toFixed(2)}…</p>`;await idle();t=performance.now()}}}
    for(const v of BY.limit.v)for(const m of BY.mergeLimit.v){const c={...Q,limit:v,mergeLimit:m},z=score(c);n++;if(z<best-1e-6){best=z;Q=c;moved=true}if(performance.now()-t>40){await idle();t=performance.now()}}}
  if(best>=1e9){$('#best').innerHTML='<p class="sub">No values meet the cut-off limit. Raise it and try again.</p>';b.disabled=false;return}
  const row=([r,i],k)=>{const a=ref(r,i,{...P,perTask:0}).sim,d=build(r,i,DEFAULTS_WITH_BUILD()).sim,z=build(r,i,Q).sim;return`<tr><td>${i.length>1?r.release:'#'+i[0]}${k?' (not tuned on)':''}</td><td class="n">${h1(a.hours)}</td><td class="n">${h1(d.hours)}</td><td class="n"><b>${h1(z.hours)}</b></td><td class="n">${h1(a.model)}</td><td class="n">${h1(z.model)}</td></tr>`};
  const ch=ALG.filter(p=>Q[p.k]!==DEFAULTS[p.k]);window._best=Q;
  $('#best').innerHTML=`<table><thead><tr><th></th><th class="n">0.6.0's plan, build h</th><th class="n">defaults, build h</th><th class="n">best, build h</th><th class="n">0.6.0's plan, model h</th><th class="n">best, model h</th></tr></thead><tbody>${sets.map(s=>row(s)).join('')}${test.map(s=>row(s,1)).join('')}</tbody></table><p class="sub" style="margin:10px 0">${n} tries. ${ch.length?'Changed from the defaults: '+ch.map(p=>`${esc(p.t.toLowerCase())} ${p.f(DEFAULTS[p.k])} → <b>${p.f(Q[p.k])}</b>`).join('; ')+'.':'The defaults were already best.'}</p><button id="use">Use these values</button>`;
  $('#use').onclick=()=>{P={...window._best};update();scrollTo({top:0})};b.disabled=false;sweeps();
};
const DEFAULTS_WITH_BUILD=()=>{const q={...DEFAULTS};PARAMS.filter(p=>p.b).forEach(p=>q[p.k]=P[p.k]);return q};
document.addEventListener('input',e=>{const k=e.target.id&&e.target.id.startsWith('i-')&&e.target.id.slice(2);if(k){P[k]=+e.target.value;focus=k;cancelAnimationFrame(update.r);update.r=requestAnimationFrame(update)}});
['plan','cmp'].forEach(i=>$('#'+i).onchange=update);['metric','hx','hy'].forEach(i=>$('#'+i).onchange=sweeps);
$('#reset').onclick=()=>{P={...DEFAULTS};update()};$('#pin').onclick=()=>{pinned={...P};cmpOpts();$('#cmp').value='pin';update()};
$('#copy').onclick=async()=>{const t=JSON.stringify(P,null,1);try{await navigator.clipboard.writeText(t)}catch{const a=document.createElement('textarea');a.value=t;document.body.append(a);a.select();document.execCommand('copy');a.remove()}$('#copy').textContent='Copied';setTimeout(()=>$('#copy').textContent='Copy values',1200)};
document.addEventListener('click',e=>{const t=e.target.closest('.tr');if(t){focus=t.dataset.k;sweeps()}const c=e.target.closest('.ht');if(c){P[$('#hx').value]=+c.dataset.x;P[$('#hy').value]=+c.dataset.y;update()}});
function light(id){const G=cur.G,keep=new Set([id]);const go=(i,m)=>{for(const n of m[i])if(!keep.has(n)){keep.add(n);go(n,m)}};go(id,G.pre);const up=new Set(keep);keep.clear();keep.add(id);go(id,G.suc);up.forEach(x=>keep.add(x));
  document.querySelectorAll('.nd').forEach(n=>n.classList.toggle('dim',!keep.has(+n.dataset.id)));document.querySelectorAll('.eg').forEach(n=>n.classList.toggle('dim',!(keep.has(+n.dataset.a)&&keep.has(+n.dataset.b))))}
let lit=null;document.addEventListener('mousemove',e=>{
  if(e.target.id==='hitL')return;const t=e.target.closest&&e.target.closest('.nd,.cutd,.jb,.mg,[data-h]');if(!t){hide();if(lit!=null){lit=null;document.querySelectorAll('.dim').forEach(n=>n.classList.remove('dim'))}return}
  if(t.dataset.h)return show(e,t.dataset.h);
  if(t.classList.contains('cutd')){const d=JSON.parse(t.dataset.c),li=(n,a)=>a.length?`<li>${n}: ${a.map(esc).join(', ')}</li>`:'';return show(e,`<b>A cut through ${d.n} tasks, cost ${d.c.toFixed(1)}</b><ul>${li('interface',d.x.soft)+li('real wait',d.x.hard)+li('same area',d.x.area)||'<li>nothing crosses</li>'}</ul>`)}
  if(t.classList.contains('mg'))return show(e,`<b>Merged</b>Both write ${esc(t.dataset.a)}`);
  if(t.classList.contains('jb')){const j=cur.sim.jobs[+t.dataset.j];return show(e,`<b>CI over ${j.ids.length} task${j.ids.length>1?'s':''} of #${j.epic}</b>Chance of red: ${int(j.p*100)}%<br>CI ${int(j.b-j.a)} min, fixing ${int(j.c-j.b)} min (expected)`)}
  const id=+t.dataset.id,n=cur.G.nodes[id];if(lit!==id){lit=id;light(id)}
  show(e,n.iface?`<b>Interfaces, round ${n.round}</b><ul>${n.names.map(x=>`<li>${esc(x)}</li>`).join('')}</ul>`:`<b>Round ${n.round}, size ${n.size}${n.merged?', merged for good':''}</b><ul>${n.titles.map(x=>`<li>${esc(x.title)}${x.writes.length?`<br><span style="color:var(--ink2)">writes ${esc(x.writes.join(', '))}</span>`:''}</li>`).join('')}</ul>`)});
let rz;addEventListener('resize',()=>{clearTimeout(rz);rz=setTimeout(update,150)});update();
