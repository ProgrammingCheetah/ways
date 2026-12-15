import json,urllib.request,concurrent.futures as cf
B="http://yagdrassyl.local:3000/api/v1/repos/zuri/ways"
def get(u):
    return json.load(urllib.request.urlopen(B+u,timeout=20))
eps=[*range(1155,1163),*range(1835,1841),*range(2013,2027),*range(2565,2570),2638,*range(2700,2714)]
def one(e):
    try:
        i=get(f"/issues/{e}"); out=[];p=1
        while True:
            c=get(f"/issues/{e}/comments?limit=50&page={p}")
            out+=c
            break
        return e,i['title'],(i.get('milestone') or {}).get('title'),[c['body'] for c in out if c['body'].startswith('<!-- zaf:plan-record')]
    except Exception as x: return e,str(x),None,[]
r=list(cf.ThreadPoolExecutor(6).map(one,eps))
json.dump(r,open('records.json','w'))
for e,t,m,c in r: print(e,m,t[:80],[len(x) for x in c])
