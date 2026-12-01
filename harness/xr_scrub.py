"""Copy source files into a research sandbox with all project/game identifying words replaced. Fails if any remain.
   usage: python -I xr_scrub.py <dest dir> <src files...>"""
import re, sys, os
REPL = [
    (r"(?i)grand\s+theft\s+auto\s*(vi|6)?", "the title"), (r"(?i)\bgta\s*(vi|6)\b", "the title"),
    (r"(?i)gta6rt", "rtlayer"), (r"(?i)\bgta\b", "title"), (r"(?i)game_scarlett_master(\.exe)?", "title.exe"),
    (r"(?i)scarlett", "console"), (r"(?i)leonida", "layer"), (r"(?i)rockstar", "studio"),
    (r"(?i)vice\s*city", "the city"), (r"(?i)\brage\b(?=\s+engine)", "engine"),
    (r"(?i)\bexe\+0x[0-9a-f]+", "exe+0xADDR"), (r"(?i)bink2console", "bink2"),
]
BAD = re.compile(r"(?i)(?<![a-z])gta|rockstar|scarlett|leonida|vice\s*city|grand\s+theft")
dest = sys.argv[1]; os.makedirs(dest, exist_ok=True)
for src in sys.argv[2:]:
    s = open(src, encoding="utf-8", errors="replace").read()
    for a, b in REPL: s = re.sub(a, b, s)
    if BAD.search(s): sys.exit(f"identifying text left in {src}: {BAD.search(s).group(0)}")
    open(os.path.join(dest, os.path.basename(src)), "w", encoding="utf-8").write(s)
    print("ok", os.path.basename(src), len(s.splitlines()))
