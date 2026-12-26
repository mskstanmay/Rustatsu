# Candidate packs with temporary names (NAME__FORK), so several versions of a source can be tried at once.
import json,re,sys,pathlib,tomllib
S=pathlib.Path(sys.argv[1]); repo=pathlib.Path(sys.argv[2])
c=json.load(open(S/'compare.json',encoding='utf-8')); dis=c['dis']; ours=set(c['ours'])
E=['madara','mangareader','zeistmanga','onemanga','pizzareader','foolslide']
core=lambda d:json.dumps({k:v for k,v in d.items() if k not in('origin','broken','title')},sort_keys=True)
out=repo/'crates/parsers/sources/updates'; out.mkdir(exist_ok=True); names=[]
for e in E:
    p=repo/f'crates/parsers/sources/{e}.toml'
    have={s['name']:core(s) for s in tomllib.loads(p.read_text(encoding='utf-8')).get('source',[])}
    txt='# candidates\n'; seen={}
    for f in('redo','wakeup','shiro'):
        t=(S/f'packs/{f}-{e}.toml').read_text(encoding='utf-8')
        for b in re.split(r'(?m)^(?=\[\[source\]\])',t)[1:]:
            b=re.split(r'(?m)^#',b)[0].rstrip()+'\n'
            d=tomllib.loads(b)['source'][0]; n=d['name']
            if n in ours and n not in dis: continue
            k=core(d)
            if have.get(n)==k or k in seen.setdefault(n,set()): continue
            seen[n].add(k); nn=f'{n}__{f.upper()}'; names.append(nn)
            txt+='\n'+re.sub(r'(?m)^broken = true\n','',b).replace(f'name = "{n}"',f'name = "{nn}"',1)
    (out/f'{e}.toml').write_text(txt,encoding='utf-8',newline='\n'); print(e,txt.count('[[source]]'))
(S/'cand.txt').write_text('\n'.join(names)+'\n')
