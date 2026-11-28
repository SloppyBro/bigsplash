# ctest quarantine (test-infra lane)

Gate: `bash harness/ctest_gate.sh <wt>`. It excludes ctest label `quarantine` and writes one line to harness/ctest_history.txt.
`CTEST_GATE_ALL=1` runs everything. A test goes here only when it fails because of a real bug that nobody is fixing yet. A test whose
expectation is stale gets fixed instead.

## Quarantined now
none. Every failure on integration 07fff42ba + boot/tests was either a stale expectation, fixed in the test, or a
real bug, fixed in the code.

## Flaky (watch; not quarantined)
- d3d12_bindless_churn_validated: failed once under -j6 and passed alone. Suspect GPU contention under
  parallel GPU tests.
  If it fails again in the gate, run it alone (`ctest -R <name> --repeat until-fail:5`) before quarantining.

## Triage of the failures listed on 2026-11-24 (boot/tests aa1e5133b, c0a815844 and later)
| test | cause | class | fix |
|---|---|---|---|
| xs_console_slots (line 254) | slot 53 (console CreateCommittedResource1) forwards null-argument calls to the PC on purpose (1e92d584f) | stale | test skips 53 in the console-block sweep |
| xs_proxy_mock (segfault) | mock heap had no GetDesc, which the title-heap sync now reads; test passed fake view-desc pointers, which the proxy now reads | stale | mock GetDesc, real CBV/sampler descs |
| shader_library (line 1072) | ShaderLibrary::load did not clear the SPIR-V word cache, so a reload served the old module | **real bug** | load() clears the cache; test reloads after rewriting the file |
| d3d12_vulkan_device (5142, 5531, 5554, 6653, 191/7136, 6428, 6936) | PC-order calls made through the console proxy (slots 44-82 are console methods there); slot 25's size-without-UAV retry; console texture Map; immediate writes to no buffer are now skipped (94937d2c7) | stale | compare against the PC device behind the proxy; expectations updated |
| d3d12_vulkan_device (6936: invalid list executed) | the check that refuses an invalid list in ExecuteCommandLists (#6610) was lost in the boot/sync3 merge 35b1b19a1 | **real bug** | restored in d3d12_com.cpp |
| d3d12_depth_resolve (refused cases "destination changed") | follows from restoring #6610: a refused list also skips its read-back copy | stale | compare only the Close answer for refused resolves |
| d3d12_existing_heap (220, 229) | slot 133 now takes textures (a texture image at the title's address) and unaligned addresses (section view or shadow) | stale | expectations updated |
| d3d12_descriptor (515) | slot 25's size-without-UAV retry through the proxy | stale | PC device checked separately |
| libhttpclient_offline (intermittent segfault, "double close rejected") | HCHttpCallPerformAsync released its call reference in Cleanup, after XAsyncComplete woke the caller: a close right after completion still saw the operation's reference, so a double close was accepted, and Cleanup then released a call the second close had already freed | **real bug** (race / use-after-free) | the reference is released before the completion is signalled; 30/30 repeats pass |
| vk_command_replay (850) | immediate writes to an address no buffer holds are skipped, not refused (94937d2c7) | stale | expect success |
