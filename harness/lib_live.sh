# Sourced by the harness lock scripts (buildlock.sh, gamelock.sh, vg6_run.sh, stallwatch.sh): process stamps.
# A marker file holds the pid (as before, so older readers keep working) and `<file>.start` the process start time
# (field 22 of /proc/<pid>/stat). A marker whose process died and whose pid was given to another process later then
# does not look alive (REVIEW_CODE2 #6). Markers without a .start file are judged by `kill -0` alone, as before.

# start_of <pid>: the process start time, empty if no such process
start_of() { sed 's/.*) //' /proc/$1/stat 2>/dev/null | awk '{print $20}'; }

# mark <file> [pid]: write the marker (pid, then <file>.start)
mark() {
  local p=${2:-$$}
  start_of $p > "$1.start"
  echo $p > "$1"
}

# unmark <file>: remove the marker and its .start
unmark() { rm -f "$1" "$1.start"; }

# alive_pid <pid> [start]: the process runs and, if a start time is given, is the same process
alive_pid() {
  [ -n "$1" ] || return 1
  kill -0 "$1" 2>/dev/null || return 1
  [ -z "${2:-}" ] && return 0
  # Cygwin start times shift after a sleep/resume (seen 11-27: +1782 ticks after a 19 h sleep), so allow 60 s of drift.
  local s; s=$(start_of $1); [ -n "$s" ] && [ $(( s > $2 ? s - $2 : $2 - s )) -le 6000 ]
}

# alive_file <file>: the process named in <file> (and <file>.start) still runs
alive_file() {
  local p s
  [ -f "$1" ] || return 1
  read -r p < "$1" 2>/dev/null
  s=$(cat "$1.start" 2>/dev/null)
  alive_pid "$p" "$s"
}
