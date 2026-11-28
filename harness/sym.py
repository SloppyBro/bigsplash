"""Symbolize host:<module>+0xOFF offsets against a module's PDB with dbghelp (local tool).

  python sym.py <exe or dll path> 0x13fd6c 0x1968a8 ...
"""
import ctypes
import ctypes.wintypes as wt
import sys

dbg = ctypes.WinDLL("dbghelp.dll")
k32 = ctypes.WinDLL("kernel32.dll")
BASE = 0x10000000


class SYMBOL_INFO(ctypes.Structure):
    _fields_ = [("SizeOfStruct", wt.ULONG), ("TypeIndex", wt.ULONG), ("Reserved", ctypes.c_uint64 * 2),
                ("Index", wt.ULONG), ("Size", wt.ULONG), ("ModBase", ctypes.c_uint64), ("Flags", wt.ULONG),
                ("Value", ctypes.c_uint64), ("Address", ctypes.c_uint64), ("Register", wt.ULONG),
                ("Scope", wt.ULONG), ("Tag", wt.ULONG), ("NameLen", wt.ULONG), ("MaxNameLen", wt.ULONG),
                ("Name", ctypes.c_char * 1024)]


class LINE64(ctypes.Structure):
    _fields_ = [("SizeOfStruct", wt.DWORD), ("Key", ctypes.c_void_p), ("LineNumber", wt.DWORD),
                ("FileName", ctypes.c_char_p), ("Address", ctypes.c_uint64)]


def main():
    h = wt.HANDLE(0x1234)
    dbg.SymSetOptions(0x2 | 0x10)  # UNDNAME | LOAD_LINES
    dbg.SymInitialize(h, None, False)
    dbg.SymLoadModuleEx.restype = ctypes.c_uint64
    dbg.SymLoadModuleEx.argtypes = [wt.HANDLE, wt.HANDLE, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint64,
                                    wt.DWORD, ctypes.c_void_p, wt.DWORD]
    base = dbg.SymLoadModuleEx(h, None, sys.argv[1].encode(), None, BASE, 0, None, 0)
    if not base:
        print("cannot load", sys.argv[1]); return 1
    for a in sys.argv[2:]:
        addr = base + int(a, 16)
        s = SYMBOL_INFO(); s.SizeOfStruct = 88; s.MaxNameLen = 1000
        disp = ctypes.c_uint64(0)
        name = "?"
        if dbg.SymFromAddr(h, ctypes.c_uint64(addr), ctypes.byref(disp), ctypes.byref(s)):
            name = f"{s.Name.decode()}+0x{disp.value:x}"
        ln = LINE64(); ln.SizeOfStruct = ctypes.sizeof(LINE64); d32 = wt.DWORD(0)
        where = ""
        if dbg.SymGetLineFromAddr64(h, ctypes.c_uint64(addr), ctypes.byref(d32), ctypes.byref(ln)):
            where = f"  {ln.FileName.decode().split(chr(92))[-1]}:{ln.LineNumber}"
        print(f"{a}  {name}{where}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
