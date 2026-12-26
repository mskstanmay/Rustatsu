import urllib.request,urllib.error,concurrent.futures as cf,sys
UA='Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36'
def g(u):
    try: r=urllib.request.urlopen(urllib.request.Request(u,headers={'User-Agent':UA,'Referer':'/'.join(u.split('/')[:3])+'/','Accept':'*/*'}),timeout=15); return u,r.status,r.read(3000000).decode('utf-8','replace')
    except urllib.error.HTTPError as e: return u,e.code,e.read(3000).decode('utf-8','replace')
    except Exception as e: return u,0,repr(e)[:150]
if __name__=='__main__':
    n=int(sys.argv[1])
    with cf.ThreadPoolExecutor(16) as p:
        for u,s,t in p.map(g,sys.argv[2:]): print(s,u,len(t),'CHALLENGE' if 'Just a moment' in t else t[:n].replace('\n',' '))
