; fill: B[gid] = A[gid] * 3 + k.  user SGPRs: s[0:1] = descriptor table T, s2 = k; s3 = tgid.x
s_load_dwordx8 s[4:11], s[0:1], 0x0
v_lshl_add_u32 v1, s3, 6, v0
v_lshlrev_b32 v1, 2, v1
s_waitcnt lgkmcnt(0)
buffer_load_dword v2, v1, s[4:7], 0 offen
s_waitcnt vmcnt(0)
v_mul_lo_u32 v2, v2, 3
v_add_nc_u32 v2, s2, v2
buffer_store_dword v2, v1, s[8:11], 0 offen
s_endpgm
