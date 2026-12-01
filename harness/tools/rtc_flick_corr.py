import sys,re,glob,collections
import numpy as np
from PIL import Image
run=sys.argv[1]; key=sys.argv[2:] 
per={}
for l in open(f'%USERPROFILE%/gta/ext/vg6_{run}.log',errors='replace'):
    if ' rtcf frame=' in l:
        kv=dict(re.findall(r'(\w+)=(\d+)',l[l.index('rtcf'):])); per[int(kv.pop('frame'))]={k:int(v) for k,v in kv.items()}
d=f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
ms=(re.search(r'frame-(\d+)\.png$',p) for p in glob.glob(d+'/frame-*.png'))
fr=[f for f in sorted(int(m.group(1)) for m in ms if m) if 1300<=f<=3600]
def rank(a):
    r=np.empty(a.size); r[a.ravel().argsort()]=np.arange(a.size); return (r-r.mean())/r.std()
L,R=[],[]
for f in fr:
    a=np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L').resize((96,54)),dtype=np.float32)[7:47]; L.append(a.mean()); R.append(rank(a))
X=[];Y=[]
for i in range(1,len(fr)):
    if fr[i]-fr[i-1]>16 or float((R[i]*R[i-1]).mean())<0.7: continue
    tot=collections.Counter()
    for f in range(fr[i-1]+1,fr[i]+1): tot.update(per.get(f,{}))
    X.append(abs(L[i]-L[i-1])); Y.append(tot)
from scipy.stats import spearmanr
for k in ['walkers_empty','uncommitted','card_tex','capped','builder_empty','gone','land_new','merged_runs','reads','builds']:
    r,p=spearmanr(X,[y.get(k,0) for y in Y]); print(f'{run} {k:14s} rho {r:+.2f} p {p:.3g} n {len(X)}')
