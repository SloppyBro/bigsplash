#!/bin/bash
# OWNER: port. runq job (between gates): delete an old golden's capture-1 once its gs2 replacement's baseline advanced.
#   usage: bash harness/gs_retire.sh <old name>   (e.g. gs_intro); the folder's derived files stay.
R=$HOME/gta/ext/rec/$1
[ -d $R/capture-1 ] || { echo "$1: no capture-1"; exit 0; }
rm -rf $R/capture-1 && echo "$1: capture-1 deleted"; df -h /c | tail -1
