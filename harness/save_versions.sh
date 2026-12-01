#!/bin/bash
# One line: the save containers of a data folder with their newest version, size and mtime, and whether any
# version differs from a reference save (the run's VG6_SAVE): the "did we checkpoint" signal.
#   save_versions.sh <data dir holding 7952987A/> [<reference dir holding 7952987A/>]
#   -> "saves Player=v7/2012B/11-24_21:44 SARC0015=v1/251744B/11-24_21:44 Settings=v1/7344B/11-24_21:44 ck=0"
#   ck=1: some container's newest version is not the reference's (the title wrote a save during the run);
#   "(was vN,KBdiff)" says how many bytes of the data blob changed (7 = only the write time and a checksum).
# Read-only: lists and stats files, writes nothing.
D=$1; REF=${2:-}
ver() {   # <container dir> -> newest version number
  ls "$1" 2>/dev/null | sed -n 's/^v\([0-9]*\)$/\1/p' | sort -n | tail -1
}
out="saves"; ck=0
for c in "$D"/7952987A/saves/*/*/*~*; do
  [ -d "$c" ] || continue
  name=$(basename "$c"); short=${name%%~*}; short=${short%ProfileSettings}
  v=$(ver "$c"); f="$c/v$v/0"
  size=$(stat -c %s "$f" 2>/dev/null || echo ?); when=$(date -r "$f" +%m-%d_%H:%M 2>/dev/null || echo ?)
  out="$out $short=v$v/${size}B/$when"
  if [ -n "$REF" ]; then
    rc=$(echo "$REF"/7952987A/saves/*/*/"$name"); r=$(ver "$rc")
    # A new version and how many bytes of its data blob differ: a rewrite of the same state differs in 7
    # (write time + a checksum: Player v7 -> v15 in the user's data, 25 Nov); real progress differs in more.
    [ "$r" != "$v" ] && { ck=1; out="$out(was v${r:-none},$(cmp -l "$rc/v$r/0" "$f" 2>/dev/null | wc -l)Bdiff)"; }
  fi
done
[ -n "$REF" ] && out="$out ck=$ck"
echo "$out"
