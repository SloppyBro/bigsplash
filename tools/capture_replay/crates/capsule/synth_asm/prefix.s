; prefix: B[0x1000 + i] = sum(C[0..=i]) for i < 256, one group of 256 threads (4 waves),
; Hillis-Steele scan in LDS with s_barrier. user SGPRs: s[0:1] = descriptor table T.
s_load_dwordx8 s[4:11], s[0:1], 0x10
v_lshlrev_b32 v1, 2, v0
s_movk_i32 s13, 0x4000
s_waitcnt lgkmcnt(0)
buffer_load_dword v2, v1, s[8:11], 0 offen
s_waitcnt vmcnt(0)
ds_write_b32 v1, v2
s_mov_b32 s12, 1
BB_loop:
s_waitcnt lgkmcnt(0)
s_barrier
v_cmp_le_u32 vcc, s12, v0
v_subrev_nc_u32 v3, s12, v0
v_lshlrev_b32 v3, 2, v3
s_and_saveexec_b64 s[14:15], vcc
ds_read_b32 v4, v3
s_waitcnt lgkmcnt(0)
v_add_nc_u32 v2, v2, v4
s_or_b64 exec, exec, s[14:15]
s_barrier
ds_write_b32 v1, v2
s_lshl_b32 s12, s12, 1
s_cmpk_lt_u32 s12, 0x100
s_cbranch_scc1 BB_loop
buffer_store_dword v2, v1, s[4:7], s13 offen
s_endpgm
