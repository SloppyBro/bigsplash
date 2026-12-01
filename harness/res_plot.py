"""res_plot.py <label...>

One PNG timeline per run: ext/shots/vg6_<label>/resources.png, from ext/res_<label>.csv and ext/pcie_<label>.txt
(vg6_run.sh samplers) plus the log's frame lines. x = seconds since game start; dashed lines: world (blue) and
anchor (red); grey bands: light builds running beside the game. Panels:
  1 ms/frame (log 5-s lines)   2 GPU sm% and power W   3 PCIe rx/tx MB/s   4 GPU memory: process dedicated/shared,
  card fb (MB)   5 process private/working set, system available (MB)   6 CPU: process (% of one core), busiest
  thread, busiest logical CPU
Drawn with PIL (no matplotlib here). vg6_judge.py does the numbers; this is for eyes.
"""
import os
import sys

from PIL import Image, ImageDraw

import vg6_judge as J

W, PH, ML, MR, MT = 1600, 170, 70, 230, 10
COLORS = [(31, 119, 180), (255, 127, 14), (44, 160, 44), (214, 39, 40), (148, 103, 189), (140, 86, 75)]


def plot(label):
    r = J.judge_run(label)
    L = J.parse_log(os.path.join(J.EXT, f'vg6_{label}.log'))
    t0 = L['start']
    if not t0:
        print(f'{label}: no log')
        return
    res, gpu = J.load_resources(label, t0)
    end = max([L['end'] or t0] + [t for t, _ in res] + [t for t, _ in gpu]) - t0
    panels = [
        ('ms/frame', [('ms/frame', [(f['t'] - t0, f['ms']) for f in L['frames']])]),
        ('GPU', [('sm %', [(t - t0, d.get('sm')) for t, d in gpu]), ('power W', [(t - t0, d.get('pwr')) for t, d in gpu])]),
        ('PCIe MB/s', [('rx (to card)', [(t - t0, d.get('rxpci')) for t, d in gpu]),
                       ('tx (from card)', [(t - t0, d.get('txpci')) for t, d in gpu])]),
        ('GPU memory MB', [('process dedicated', [(t - t0, d.get('gpu_ded_mb')) for t, d in res]),
                           ('process shared', [(t - t0, d.get('gpu_shr_mb')) for t, d in res]),
                           ('card fb used', [(t - t0, d.get('fb')) for t, d in gpu])]),
        ('RAM MB', [('private', [(t - t0, d.get('private_mb')) for t, d in res]),
                    ('working set', [(t - t0, d.get('ws_mb')) for t, d in res]),
                    ('system available', [(t - t0, d.get('avail_mb')) for t, d in res])]),
        ('CPU %', [('process (1 core = 100)', [(t - t0, d.get('proc_cpu_core')) for t, d in res]),
                   ('busiest thread', [(t - t0, d.get('proc_thread_max')) for t, d in res]),
                   ('busiest logical CPU', [(t - t0, d.get('core_max')) for t, d in res])]),
    ]
    H = MT + len(panels) * (PH + 22) + 30
    img = Image.new('RGB', (W, H), 'white')
    dr = ImageDraw.Draw(img)
    xs = lambda x: ML + (W - ML - MR) * x / max(end, 1)
    builds = [t - t0 for t, d in res if d.get('builds', 0) > 0]
    marks = []
    if L['world']:
        marks.append((L['world'][0] - t0, (31, 119, 180), 'world'))
    if r.get('anchor_s') is not None:
        marks.append((r['anchor_s'], (214, 39, 40), 'anchor'))
    for i, (title, series) in enumerate(panels):
        y0 = MT + i * (PH + 22) + 16
        y1 = y0 + PH
        vals = [v for _, pts in series for _, v in pts if v is not None]
        vmax = max(vals) * 1.05 if vals else 1
        if title == 'ms/frame':
            vmax = min(vmax, 2500)
        for b in builds:
            dr.rectangle([xs(b), y0, xs(b + 1), y1], fill=(225, 225, 225))
        dr.rectangle([ML, y0, W - MR, y1], outline=(160, 160, 160))
        dr.text((4, y0 - 14), f'{title} (max {vmax / 1.05:.0f})', fill='black')
        dr.text((ML - 40, y0), f'{vmax:.0f}', fill=(90, 90, 90))
        dr.text((ML - 20, y1 - 10), '0', fill=(90, 90, 90))
        for x, col, name in marks:
            for yy in range(y0, y1, 6):
                dr.line([xs(x), yy, xs(x), min(yy + 3, y1)], fill=col)
            if i == 0:
                dr.text((xs(x) + 3, y0 + 2), f'{name} {x:.0f}s', fill=col)
        for k, (name, pts) in enumerate(series):
            col = COLORS[k % len(COLORS)]
            pts = [(xs(x), y1 - (y1 - y0) * min(v, vmax) / vmax) for x, v in pts if v is not None and 0 <= x <= end]
            if len(pts) > 1:
                dr.line(pts, fill=col, width=2)
            dr.text((W - MR + 8, y0 + 14 * k), name, fill=col)
    for s in range(0, int(end) + 1, 30):
        dr.text((xs(s) - 8, H - 24), f'{s}s', fill='black')
    dr.text((W - MR + 8, H - 24), f'vg6_{label} {r.get("verdict", "")}', fill='black')
    out = os.path.join(J.EXT, 'shots', f'vg6_{label}', 'resources.png')
    os.makedirs(os.path.dirname(out), exist_ok=True)
    img.save(out)
    print(out)


if __name__ == '__main__':
    for lab in sys.argv[1:]:
        plot(lab)
