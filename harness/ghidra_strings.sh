#!/bin/bash
# Search the Ghidra project's defined strings (ASCII and UTF-16) by regex, with the code referencing each.
#   ghidra_strings.sh <out.txt> <max refs per string> <regex> [<regex> ...]   (case-insensitive, Java syntax)
#   e.g. ghidra_strings.sh $HOME/gta/scratch_q/skip.txt 8 'skip' 'debug.?menu' 'checkpoint'
# Read-only, no decompiling (ghidra_q.sh <out> <rva> decompiles a hit). Project: GHIDRA_PROJECT (default ghidra_deep).
# One Ghidra process at a time (shares ghidra_q.sh's lock). Output holds game strings: keep it outside any repo.
OUT=$1; shift
H=$HOME/gta/harness
PROJ=$(cygpath -w "${GHIDRA_PROJECT:-$HOME/gta/ghidra_deep}")
LOCK=$H/.ghidra_lock
until mkdir "$LOCK" 2>/dev/null; do sleep 3; done
trap 'rmdir "$LOCK"' EXIT
MAX=$1; shift
# The regexes go in a file: cmd.exe (analyzeHeadless.bat) eats ^ and splits arguments at commas.
PATS=$(mktemp --suffix=.txt); printf '%s
' "$@" > "$PATS"; trap 'rmdir "$LOCK"; rm -f "$PATS"' EXIT
WOUT=$(cygpath -w "$OUT"); ARGS="'$MAX' '$(cygpath -w "$PATS")'"
powershell -NoProfile -c "\$env:JAVA_HOME='C:\Program Files\Eclipse Adoptium\jdk-25.0.5.10002-hotspot'; \$env:GHIDRA_HEADLESS_MAXMEM='12G'; & '%USERPROFILE%\AppData\Local\Programs\ghidra_12.2_PUBLIC\support\analyzeHeadless.bat' '$PROJ' gta6 -process game_scarlett_master.exe -noanalysis -readOnly -scriptPath '$(cygpath -w $H/ghidra)' -postScript StringXrefs.java '$WOUT' $ARGS 2>&1 | Select-String -Pattern 'ERROR|Exception|usage' | Select-Object -First 5" < /dev/null
echo "wrote $OUT ($(grep -c '^[0-9a-f]' "$OUT" 2>/dev/null) strings)"
