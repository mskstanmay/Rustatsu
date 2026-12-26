import json,sys,re,html,pathlib,urllib.request,urllib.error,ssl,concurrent.futures as cf,collections
S=pathlib.Path(sys.argv[1]); c=json.load(open(S/'compare.json',encoding='utf-8'))
t=(S/'everythingmoe/index.html').read_text(encoding='utf-8',errors='replace')
secs=[(m.start(),m.group(1)) for m in re.finditer(r'<div\s+id="sec-([^"]+)"',t)]
moe={}
for i,(p,n) in enumerate(secs):
    if n in('manga','manhwa'):
        for it in re.split(r'(?=<div data-rank)',t[p:secs[i+1][0]])[1:]:
            m=re.search(r'data-link="https?://([^/"]+)',it); nm=html.unescape(re.sub('<[^>]+>','',it.split('</a>')[0])).strip()
            if m: moe[re.sub(r'^\d+\.\s*','',nm).strip()]=(n,m.group(1))
UA='Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36'
def get(d):
    try:
        r=urllib.request.urlopen(urllib.request.Request('https://'+d+'/',headers={'User-Agent':UA,'Accept':'text/html'}),timeout=12); b=r.read(400000).decode('utf-8','replace'); st=r.status; final=re.sub(r'^https?://([^/]+).*',r'\1',r.url)
    except urllib.error.HTTPError as e: b=e.read(50000).decode('utf-8','replace'); st=e.code; final=d
    except Exception as e: return d,'down',type(e).__name__
    if 'Just a moment' in b or 'challenge-platform' in b and st in(403,503): return d,'challenge',st
    return d,'ok' if st==200 else 'http',(st,final,len(b),(re.findall(r'<title[^>]*>([^<]*)',b) or [''])[0].strip()[:50])
doms={x['domains'][0] for k in('new','moved') for v in c[k].values() for x in v if x['domains']}|{d for _,d in moe.values()}
with cf.ThreadPoolExecutor(48) as p: res={d:(k,i) for d,k,i in p.map(get,sorted(doms))}
json.dump(dict(res=res,moe=moe),open(S/'probe.json','w'),indent=1)
print(len(doms),collections.Counter(k for k,_ in res.values()))
known=collections.defaultdict(list)
for src in('base',):
    for n,x in c[src].items():
        for d in x['domains']: known[d.replace('www.','')].append(n)
for k in('new','moved'):
    for n,v in c[k].items():
        for x in v:
            for d in x['domains']: known[d.replace('www.','')].append(n+'*')
print('--- directory')
for n,(s,d) in moe.items(): print(s,n,d,res[d], sorted(set(known.get(d.replace('www.',''),[])))[:3])
print('--- new'); g=collections.defaultdict(list)
for n,v in c['new'].items():
    x=v[0]; r=[res.get(y['domains'][0],('?',))[0] if y['domains'] else '?' for y in v]
    g[x['base'],x['domains'][0] if x['domains'] else '?'].append((n,x['lang'],x['type'],'BROKEN' if all(y['broken'] for y in v) else '',r[0]))
for (b,d),l in sorted(g.items()): print(b,d,res.get(d,'?')[0],len(l),l[:1])
print('--- moved')
for n,v in c['moved'].items():
    o=[f"{x['fork']}:{x['domains'][0]}={res[x['domains'][0]][0]}{'(broken)' if x['broken'] else ''}" for x in v]
    if any('=ok' in y for y in o): print(n,c['base'][n]['domains'][:1],v[0]['base'],v[0]['lang'],'reg' if n in c['ours'] else 'UNREG',(c['dis'].get(n) or 'ENABLED')[:30] if n in c['ours'] else '',o[:2])
