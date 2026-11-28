#!/bin/bash
# rdc-cli with our venv and the locally built RenderDoc Python module (RenderDoc 1.47 bindings for Python 3.12).
#   usage: harness/rdc.sh <rdc args>      e.g. harness/rdc.sh doctor ; harness/rdc.sh open capture.rdc
export RENDERDOC_PYTHON_PATH="$(cygpath -w $HOME/gta/tools/renderdoc-py)"
exec $HOME/gta/tools-venv/Scripts/rdc "$@"
