import re,sys,json,pathlib,tomllib,collections
S=pathlib.Path(sys.argv[1]); repo=pathlib.Path(sys.argv[2]); up=pathlib.Path(sys.argv[3])
def scan(root):
    out={}
    for p in root.rglob('*.kt'):
        t=p.read_text(encoding='utf-8',errors='replace')
        for m in re.finditer(r'@MangaSourceParser\(\s*"([^"]+)"\s*,\s*"([^"]+)"(?:\s*,\s*"([^"]*)")?(?:\s*,\s*(?:type\s*=\s*)?ContentType\.(\w+))?',t):
            body=t[m.end():m.end()+1500]
            c=re.search(r'\)\s*:\s*\n?\s*(\w+)\s*\(',body); d=re.search(r'"([a-z0-9][a-z0-9.-]+\.[a-z]{2,})"',body)
            keys=re.search(r'ConfigKey\.Domain\(([^)]*)\)',t)
            doms=re.findall(r'"([^"]+)"',keys.group(1)) if keys and c and c.group(1) in('AbstractMangaParser','PagedMangaParser','SinglePageMangaParser','LegacyPagedMangaParser') else ([d.group(1)] if d else re.findall(r'"([^"]+)"',keys.group(1)) if keys else [])
            out[m.group(1)]=dict(title=m.group(2),lang=m.group(3) or '',type=m.group(4) or 'MANGA',base=c.group(1) if c else '?',domains=doms,broken='@Broken' in t[:m.start()+600],file=str(p.relative_to(root)))
    return out
base=scan(up); forks={f:scan(S/f) for f in('redo','wakeup','shiro','hanten')}
ours={s['name'] for s in json.load(open(S/'all.json',encoding='utf-8'))}
dis={l.split('#')[0].strip():l.split('#',1)[1].strip() for l in open(repo/'crates/parsers/sources/disabled-sources.txt',encoding='utf-8') if '#' in l and l[0]!='#'}
moved={}; new={}
for f,d in forks.items():
    for n,x in d.items():
        x=dict(x,fork=f)
        if n not in base: new.setdefault(n,[]).append(x)
        elif x['domains'] and x['domains']!=base[n]['domains']: moved.setdefault(n,[]).append(x)
print('base',len(base),{f:len(d) for f,d in forks.items()})
print('new',len(new),'moved',len(moved),'moved&disabled',sum(n in dis for n in moved),'moved&enabled',sum(n in ours and n not in dis for n in moved),'moved&unregistered',sum(n not in ours for n in moved))
print('new by base',collections.Counter(v[0]['base'] for v in new.values()).most_common(40))
print('new by lang',collections.Counter(v[0]['lang'] for v in new.values()).most_common(12), 'broken',sum(all(x['broken'] for x in v) for v in new.values()))
json.dump(dict(new=new,moved=moved,dis=dis,ours=sorted(ours),base=base),open(S/'compare.json','w',encoding='utf-8'),indent=1)
