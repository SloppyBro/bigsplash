#!/bin/bash
# Ask the analysed Ghidra project about exe RVAs: containing function, callers, decompiled C.
# usage: ghidra_q.sh <out.txt> <rva> [<rva> ...]      e.g. ghidra_q.sh $HOME/gta/q1.txt 13360a3 2474606
# One query at a time (the project allows one process); output stays outside any repo (decompiled game code).
OUT=$1; shift
LOCK=$HOME/gta/harness/.ghidra_lock
until mkdir "$LOCK" 2>/dev/null; do sleep 3; done
trap 'rmdir "$LOCK"' EXIT
WOUT=$(cygpath -w "$OUT")
powershell -NoProfile -c "\$env:JAVA_HOME='C:\Program Files\Eclipse Adoptium\jdk-25.0.5.10002-hotspot'; \$env:GHIDRA_HEADLESS_MAXMEM='12G'; & '%USERPROFILE%\AppData\Local\Programs\ghidra_12.2_PUBLIC\support\analyzeHeadless.bat' %USERPROFILE%\gta\ghidra_proj gta6 -process game_scarlett_master.exe -noanalysis -readOnly -scriptPath %USERPROFILE%\gta\ghidra_proj -postScript LeonidaQuery.java '$WOUT' $* 2>&1 | Select-String -Pattern 'ERROR|Exception' | Select-Object -First 5" < /dev/null
echo "wrote $OUT"
