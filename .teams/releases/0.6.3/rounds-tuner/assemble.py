import json
d=json.load(open('data.json'))
for r in d:
    for i in r['items']: i.pop('goal',None);i.pop('provides',None);i.pop('needs',None);i.pop('beh',None)
h=open('page.html').read()
for k,v in(('/*DATA*/',json.dumps(d,separators=(',',':')).replace('</','<\\/')),('/*ENGINE*/',open('engine.js').read()),('/*APP*/',open('app.js').read())): h=h.replace(k,v)
open('rounds-tuner.html','w').write(h);print(len(h))
