import glob,re,sys
from PIL import Image
import numpy as np
for run in sys.argv[1:]:
    d=f'%USERPROFILE%/gta/ext/shots/vg6_{run}'
    fr=sorted(int(re.search(r'frame-(\d+)\.png',f).group(1)) for f in glob.glob(d+'/frame-*.png'))
    fr=[f for f in fr if 1650<=f<=3100][::4]
    if not fr: print(run,'none'); continue
    l=[np.asarray(Image.open(f'{d}/frame-{f}.png').convert('L'),dtype=np.float32)[60:480].mean() for f in fr]
    print(f'{run}: n {len(l)} office luma mean {np.mean(l):.1f} median {np.median(l):.1f} p90 {np.percentile(l,90):.1f}')
c=[np.asarray(Image.open(f).convert('L'),dtype=np.float32) for f in sorted(glob.glob('%USERPROFILE%/gta/ext/shots/refvid/save1129/v_10[0-5]*.png'))]
print('console v_1002-1056:', ' '.join(f'{x[int(x.shape[0]*.11):int(x.shape[0]*.89)].mean():.1f}' for x in c))
