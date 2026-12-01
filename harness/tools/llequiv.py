"""llequiv.py a.ll b.ll: are two DXIL disassemblies equal up to SSA renaming, reordering of pure
instructions and operand order of commutative ops? Side-effect / call instructions are compared in order."""
import re, sys, hashlib

COMM = {'add', 'mul', 'xor', 'and', 'or', 'fadd', 'fmul'}
DEF = re.compile(r'^\s*(%[\w.]+) = (.*)$')
VAR = re.compile(r'%[\w.]+')

def h(s):
    return hashlib.md5(s.encode()).hexdigest()[:16]

def analyse(path):
    lines = open(path, encoding='latin1').read().splitlines()
    body = []
    infn = False
    for ln in lines:
        if ln.startswith('define '):
            infn = True
            continue
        if infn and ln.startswith('}'):
            infn = False
            continue
        if infn and ln.strip() and not ln.strip().startswith(';'):
            body.append(ln.split(', !')[0].rstrip())
    defs = {}
    order = []
    label = 'entry'
    for i, ln in enumerate(body):
        if re.match(r'^[\w.]+:', ln):
            label = ln.split(':')[0]
            order.append(('label', None, ln))
            continue
        m = DEF.match(ln)
        if m:
            defs[m.group(1)] = (m.group(2), label, i)
            order.append(('def', m.group(1), m.group(2)))
        else:
            order.append(('eff', None, ln))
    memo = {}
    def vh(v, depth=0):
        if v not in defs:
            return v  # arg / global
        if v in memo:
            return memo[v]
        rhs, lab, i = defs[v]
        op = rhs.split()[0]
        if op == 'phi' or op == 'call' or op == 'load' or depth > 400:
            # anchored: phi by block + its position among phis, calls/loads by their text with operand hashes
            memo[v] = 'A:' + op + ':' + lab  # provisional to break cycles
            if op == 'phi':
                memo[v] = h('phi|' + lab + '|' + str(sum(1 for k, d in defs.items() if d[1] == lab and d[0].startswith('phi') and d[2] < i)))
                return memo[v]
        toks = VAR.split(rhs)
        vs = VAR.findall(rhs)
        hs = [vh(x, depth + 1) for x in vs]
        if op in COMM and len(hs) == 2:
            hs = sorted(hs)
            res = h(op + '|' + toks[0] + '|' + '|'.join(hs))
        else:
            res = h('|'.join(t + (hs[k] if k < len(hs) else '') for k, t in enumerate(toks)))
        memo[v] = res
        return res
    seq = []
    for kind, v, txt in order:
        if kind == 'label':
            seq.append(txt)
        elif kind == 'eff':
            toks = VAR.split(txt)
            vs = VAR.findall(txt)
            seq.append('|'.join(t + (vh(vs[k]) if k < len(vs) else '') for k, t in enumerate(toks)))
        else:
            op = txt.split()[0]
            if op in ('call', 'load', 'store'):
                seq.append('call:' + vh(v))
    allh = sorted(vh(v) for v in defs)
    return seq, allh

a = analyse(sys.argv[1])
b = analyse(sys.argv[2])
print('effects in order equal:', a[0] == b[0], '| value multiset equal:', a[1] == b[1], '| defs', len(a[1]), len(b[1]))
