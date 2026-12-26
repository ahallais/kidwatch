import struct, sys
def uleb(b, o):
    r = s = 0
    while True:
        x = b[o]; o += 1; r |= (x & 0x7f) << s; s += 7
        if x < 0x80: return r, o
def load(p):
    b = open(p, 'rb').read()
    u = lambda o: struct.unpack_from('<I', b, o)[0]
    sn, so, tn, to, pn, po = u(0x38), u(0x3C), u(0x40), u(0x44), u(0x48), u(0x4C)
    mn, mo = u(0x58), u(0x5C)
    def s(i):
        off = u(so + 4*i); _, off = uleb(b, off)
        return b[off:b.index(b'\0', off)].decode('utf-8', 'replace')
    t = lambda i: s(u(to + 4*i))
    def proto(i):
        ret = t(u(po + 12*i + 4)); pl = u(po + 12*i + 8); ps = []
        if pl:
            n = u(pl); ps = [t(struct.unpack_from('<H', b, pl+4+2*k)[0]) for k in range(n)]
        return '(' + ''.join(ps) + ')' + ret
    out = []
    for i in range(mn):
        c, pr, nm = struct.unpack_from('<HHI', b, mo + 8*i)
        out.append((t(c), s(nm), proto(pr)))
    return out
cls = sys.argv[1]
for p in sys.argv[2:]:
    for c, n, d in load(p):
        if c == cls: print(p.split('/')[-1], c, n, d)

def subclasses(p, sup):
    b = open(p, 'rb').read()
    u = lambda o: struct.unpack_from('<I', b, o)[0]
    so, to = u(0x3C), u(0x44)
    def s(i):
        off = u(so + 4*i); _, off = uleb(b, off)
        return b[off:b.index(b'\0', off)].decode('utf-8', 'replace')
    t = lambda i: s(u(to + 4*i))
    cn, co = u(0x60), u(0x64)
    return [t(u(co+32*i)) for i in range(cn) if u(co+32*i+8) != 0xFFFFFFFF and t(u(co+32*i+8)) == sup]
