import json,re,socket,urllib.request,collections,concurrent.futures as cf,pathlib,sys
repo=pathlib.Path(sys.argv[1])
def doh(h):
    for u in('https://cloudflare-dns.com/dns-query','https://dns.google/resolve'):
        try:
            d=json.load(urllib.request.urlopen(urllib.request.Request(f'{u}?name={h}&type=A',headers={'Accept':'application/dns-json','User-Agent':'curl/8'}),timeout=8))
            return d['Status'],[a['data'] for a in d.get('Answer',[]) if a['type']==1]
        except Exception as e: err=type(e).__name__
    return err,[]
def sysd(h):
    try: return socket.gethostbyname(h)
    except OSError: return None
a=json.load(open('all.json',encoding='utf-8'))
import tomllib
doms=collections.defaultdict(set)
for x in [x for i in('00','01','02') for x in json.load(open(f'res-{i}.json',encoding='utf-8'))]:
    m=re.search(r'https?://([^/)]+)',x['detail'] or '')
    if m and 'error sending' in x['detail']: doms[m.group(1)].add(x['source'])
for d,(k,i) in json.load(open('probe.json'))['res'].items():
    if k=='down': doms[d].add('probe')
c=json.load(open('compare.json',encoding='utf-8'))
for n,why in c['dis'].items():
    if 'connection/DNS' in why and n in c['base']:
        for d in c['base'][n]['domains'][:1]: doms[d].add(n)
def f(h): return h,sysd(h),doh(h)
with cf.ThreadPoolExecutor(32) as p: r=list(p.map(f,sorted(doms)))
print(len(r),'domains; status:',collections.Counter((bool(s),str(d[0]),bool(d[1])) for _,s,d in r),'(system resolves, public status, public has address)')
alive=[(h,s,d[1][:1],sorted(doms[h])[:3]) for h,s,d in r if d[1] and (not s)]
print('blocked/failed only here:',len(alive)); [print(' ',*x) for x in alive]
json.dump([x[0] for x in alive],open('dnsblocked.json','w'))
