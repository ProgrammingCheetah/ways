import json,os,re,sys,tomllib,collections
W=os.path.abspath(os.path.dirname(os.path.abspath(__file__))+'/../../../..')+'/'
sys.path.insert(0,W+'.teams/releases/0.6.0/plan-graph/reference'); sys.dont_write_bytecode=True
from optimize import optimize,baseline,Refused
REL={'0.6.2':range(1835,1841),'0.6.3':range(2013,2027),'0.6.4':[*range(2565,2570),2638],'0.6.5':range(2700,2714)}
recs={e:(t,c) for e,t,m,c in json.load(open('records.json'))}
csv=lambda s:[x.strip() for x in s.split(',') if x.strip() and x.strip().lower()!='none']
def vocab(v):
    t=open(W+f'.teams/releases/{v}/design.md').read()
    b=re.search(r'```toml vocabulary\n(.*?)\n```',t,re.S).group(1)
    return tomllib.loads(b)
out=[];warn=collections.Counter()
for rel,eps in REL.items():
    names=vocab(rel)['names']; nosig={n for n,d in names.items() if d.get('no_signature')}
    items=[];epics=[]
    for e in eps:
        if e not in recs or not recs[e][1]: continue
        title,cs=recs[e]; own={}; order=[]
        for body in cs:
            parts=re.split(r'\n(?=Task: )',body)
            nosig|={m.group(1) for m in re.finditer(r'^- no signature ([^\s:]+)',parts[0],re.M)}
            for m in re.finditer(r'Drop: (.*)',body): warn['drop']+=1
            for p in parts[1:]:
                f={}
                for l in p.splitlines():
                    m=re.match(r'(Task|Node|Size|Writes|Provides|Needs|Needs behaviour|Goal): ?(.*)$',l)
                    if m and m.group(1) not in f: f[m.group(1)]=m.group(2).strip()
                it=dict(id=f['Node'],title=f['Task'],goal=f.get('Goal',''),size={'XS':1,'S':1,'M':2,'L':4}[f['Size']],writes=csv(f.get('Writes','')),
                        provides=csv(f.get('Provides','')),needs=csv(f.get('Needs','')),beh=csv(f.get('Needs behaviour','')),epic=e)
                if it['id'] in own: warn['dup']+=1
                own[it['id']]=it
        epics.append(dict(id=e,title=title)); items+=own.values()
    prov=collections.defaultdict(list)
    for i,it in enumerate(items):
        for n in it['provides']: prov[n].append(i)
    for n,p in prov.items():
        if len(p)>1: warn['two-providers '+rel+' '+n]+=1
    prov={n:p[0] for n,p in prov.items()}
    nm={}
    def add(key,p,u,hard):
        d=nm.setdefault(key,dict(name=key,provider=p,hard=hard,users=[]))
        if u not in d['users'] and u!=p: d['users'].append(u)
    for i,it in enumerate(items):
        for n in it['needs']:
            if n in prov: add(n,prov[n],i,n in nosig)
        for n in it['beh']:
            if n in prov: add('behaviour of '+n if n not in nosig else n,prov[n],i,True)
    nl=[d for d in nm.values() if d['users']]
    # the 0.6.0 reference, epic by epic
    ref=[]
    for ep in epics:
        mine=[i for i,it in enumerate(items) if it['epic']==ep['id']]
        ms=set(mine); outside={};shared=set(); nd=[]
        for i in mine: nd.append(dict(id=items[i]['id'],epic=str(ep['id']),behaviours=[dict(text=items[i]['title'],size=items[i]['size'],writes=items[i]['writes'],provides=[],needs=[])]))
        pos={i:k for k,i in enumerate(mine)}
        for d in nl:
            ui=[u for u in d['users'] if u in ms]; uo=[u for u in d['users'] if u not in ms]
            if d['provider'] in ms:
                nd[pos[d['provider']]]['behaviours'][0]['provides'].append(d['name'])
                if uo and not d['hard']: shared.add(d['name'])
                for u in ui: nd[pos[u]]['behaviours'][0]['needs'].append(d['name'])
        plan=dict(limit=2,lanes=4,nodes=nd,no_signature=[d['name'] for d in nl if d['hard']],shared=sorted(shared),outside={})
        try: o,m=optimize(plan,'all','one')
        except Refused as x: print(rel,ep['id'],'REFUSED',x); ref.append(None); continue
        bid={items[i]['id']:i for i in mine}; ids=[n['id'] for n in o['nodes']]
        ref.append(dict(epic=ep['id'],nodes=[dict(iface=n['kind']=='interface',items=[] if n['kind']=='interface' else [bid[x] for x in n['id'].split('+')],names=len(n['behaviours']) if n['kind']=='interface' else 0,label=n['id']) for n in o['nodes']],
            edges=[[ids.index(a['from']),ids.index(a['to']),a['needs']] for a in o['orders']],chain=m['chain']))
    out.append(dict(release=rel,epics=epics,items=items,names=nl,ref=ref))
    print(rel,'items',len(items),'max epic',max(collections.Counter(i['epic'] for i in items).values()),'names',len(nl),'hard',sum(d['hard'] for d in nl),'chains',[r and r['chain'] for r in ref])
print(dict(warn)); json.dump(out,open('data.json','w'),separators=(',',':'))
import os;print(os.path.getsize('data.json'))
