#!/bin/bash
# Who references these exe RVAs (globals, tables, functions): ghidra_refs.sh <out.txt> <rva> [<rva> ...]
# Read-only, on GHIDRA_PROJECT (default ghidra_deep); shares ghidra_q.sh's lock. Decompile a hit with ghidra_q.sh.
OUT=$1; shift
H=$HOME/gta/harness
PROJ=$(cygpath -w "${GHIDRA_PROJECT:-$HOME/gta/ghidra_deep}")
LOCK=$H/.ghidra_lock
until mkdir "$LOCK" 2>/dev/null; do sleep 3; done
trap 'rmdir "$LOCK"' EXIT
powershell -NoProfile -c "\$env:JAVA_HOME='C:\Program Files\Eclipse Adoptium\jdk-25.0.5.10002-hotspot'; \$env:GHIDRA_HEADLESS_MAXMEM='12G'; & '%USERPROFILE%\AppData\Local\Programs\ghidra_12.2_PUBLIC\support\analyzeHeadless.bat' '$PROJ' gta6 -process game_scarlett_master.exe -noanalysis -readOnly -scriptPath '$(cygpath -w $H/ghidra)' -postScript DataRefs.java '$(cygpath -w "$OUT")' $* 2>&1 | Select-String -Pattern 'ERROR|Exception|rror' | Select-Object -First 8" < /dev/null
echo "wrote $OUT"
