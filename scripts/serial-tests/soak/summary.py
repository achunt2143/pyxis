# The numbers of a soak: `summary.py OUT...` (what run.sh wrote).
import re,sys
for n in sys.argv[1:]:
    L=open(n,errors='replace').read().replace('\r','').split('\n')
    print('=====',n)
    for kind in ('closed','open'):
        ks='evo evofd evoth echo echofd echoth shell shellproc apps appproc avail slab shmem wmb rmb log var zomb procs anim wins up'.split()
        print(kind,' '.join(ks))
        for l in L:
            m=re.match(r'SAMPLE (boot|'+kind+r'\d*) (.*)',l)
            if m:
                d=dict(x.split('=',1) for x in m[2].split() if '=' in x); print(m[1],*[d.get(k) for k in ks])
    app={}
    for l in L:
        m=re.match(r'LAUNCH (\w+) (\d+) (\S+)',l)
        if m: app.setdefault(m[1],[]).append(int(m[2]) if m[3]!='NEVER' else -1)
    for a in app: print(a,app[a])
    print('CLOSED',[re.findall(r'CLOSED (\d+) leftover_procs=(\S*) wins=(\d)',l)[0] for l in L if re.match(r"CLOSED \d",l)])
    for p in ('IDLE','HEALTH','SERVICES failed','LOCKED','DESKTOP','FAIL'):
        s={}
        for l in L:
            if l.startswith(p): s[l]=s.get(l,0)+1
        print('\n'.join(f'{k} x{v}' for k,v in s.items()))
