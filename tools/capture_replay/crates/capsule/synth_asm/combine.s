; combine: C[gid] = B[gid] + A[gid + 1] through raw 64-bit guest addresses.
; user SGPRs: s[0:1] = &B, s[2:3] = &A, s[4:5] = &C; s6 = tgid.x
v_lshl_add_u32 v1, s6, 6, v0
v_lshlrev_b32 v1, 2, v1
global_load_dword v2, v1, s[0:1]
v_add_nc_u32 v3, 4, v1
global_load_dword v4, v3, s[2:3]
v_add_co_u32 v5, vcc, s4, v1
v_mov_b32 v6, s5
v_add_co_ci_u32 v6, vcc, 0, v6, vcc
s_waitcnt vmcnt(0)
v_add_nc_u32 v2, v2, v4
global_store_dword v[5:6], v2, off
s_endpgm
