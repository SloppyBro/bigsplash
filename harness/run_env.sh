# Shared run environment: every game-run script sources this (bash: source $HOME/gta/harness/run_env.sh).
export LEONIDA_D3D12=vulkan LEONIDA_UNIMPLEMENTED=${LEONIDA_UNIMPLEMENTED:-log} LEONIDA_STUB_PIPELINES=${LEONIDA_STUB_PIPELINES:-1}
export LEONIDA_ARENA_MB=${LEONIDA_ARENA_MB:-4095} LEONIDA_ASYNC_PIPELINE_THREADS=${LEONIDA_ASYNC_PIPELINE_THREADS:-8}
export LEONIDA_PIPELINE_CACHE=${LEONIDA_PIPELINE_CACHE:-'%USERPROFILE%\gta\harness\pipeline_cache_v3.bin'}
export LEONIDA_SHADERS=${LEONIDA_SHADERS:-'%USERPROFILE%\Documents\Leonida\work\shaders\spirv_v3;%USERPROFILE%\Documents\Leonida\work\embedded\spirv_v3'}
export LEONIDA_BCPACK_TABLES=${LEONIDA_BCPACK_TABLES:-'%USERPROFILE%\gta\ext\VIctory\crates\victory-formats\src\bcpack-tables.bin'}   # exact BCPack tables (local file, never committed); replaces HISTORY+LENIENT
export LEONIDA_TSHARP_ADOPT=${LEONIDA_TSHARP_ADOPT:-1}   # 15:30 24 Nov: verified (logo glow back, run wt-boot_1124_152526)
export LEONIDA_PSO_RECORD=${LEONIDA_PSO_RECORD:-%USERPROFILE%/gta/harness/pso_records.txt}   # 15:33: every run grows the PSO record file (first bind only; cheap)
# 16:40 24 Nov: default corpus -> spirv_v3a (misaligned-PSB fix b1fa9e192; the v3 corpus faults on NVIDIA in mesh shaders)
export LEONIDA_SHADERS=${LEONIDA_SHADERS_OVERRIDE:-'%USERPROFILE%\Documents\Leonida\work\shaders\spirv_v3a;%USERPROFILE%\Documents\Leonida\work\embedded\spirv_v3a'}
export LEONIDA_PIPELINE_CACHE=${LEONIDA_PIPELINE_CACHE_OVERRIDE:-'%USERPROFILE%\gta\harness\pipeline_cache_v3a.bin'}
export LEONIDA_TITLE_TEXTURES=${LEONIDA_TITLE_TEXTURES:-1}   # 16:58 24 Nov: page-mapping alias + title textures: no device loss, panels get data (run wt-boot_1124_165001)
export LEONIDA_TIE_EVICT=${LEONIDA_TIE_EVICT:-0}   # 18:48 24 Nov: A/B dl-evict alive 120 s vs base/wait dying <20 s -> stand-in eviction corrupts
