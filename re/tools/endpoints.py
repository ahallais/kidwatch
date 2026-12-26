import os, re, sys, json
root = sys.argv[1]
# Paths can have several segments (settings/wifi/query, appstore/app/applist); skip date formats.
EP = re.compile(r'new (?!SimpleDateFormat\b)[\w.]+\("([a-zA-Z][a-zA-Z0-9]*(?:/[a-zA-Z0-9_]+)+)"(?:, \d+)?\)')
# Request subclasses that hard-code their path: `super("path")` in a no-arg constructor -> `new pkg.Cls()`
FIXED = {}
for dp, _, fs in os.walk(root):
    for f in fs:
        if not f.endswith('.java'): continue
        p = os.path.join(dp, f)
        src = open(p, encoding='utf-8', errors='replace').read()
        if not (re.search(r'extends com\.qihoo\.kids\.watch\.lib\.core\.net\.b\b', src) or (re.search(r'extends b\b', src) and 'import com.qihoo.kids.watch.lib.core.net.b;' in src)): continue
        cls = os.path.relpath(p, root)[:-5].replace('/', '.')
        m = re.search(r'public \w+\(\) \{\s*super\("([^"]+)"\)', src)
        if m:
            FIXED[re.escape(cls) + r'\(\)'] = m.group(1)
        # int constructor with a switch: default path + `case N: super("other")`
        m = re.search(r'public \w+\(int i10\) \{\s*super\("([^"]+)"\);(.*?)\n    \}', src, re.S)
        if m:
            cases = dict(re.findall(r'case (\d+):\s*super\("([^"]+)"\)', m.group(2)))
            for n, path in cases.items():
                FIXED[re.escape(cls) + r'\(' + n + r'\)'] = path
            FIXED[re.escape(cls) + r'\((?!' + '|'.join(cases) + r'\))\d+\)'] = m.group(1)
_EP = EP
class _Both:
    def search(self, l):
        m = _EP.search(l)
        if m: return m
        for cls, path in FIXED.items():
            if re.search(r'new ' + cls, l):
                return re.match(r'(.*)', path)
        return None
EP = _Both()
PARAM = re.compile(r'\.b\(([^;]*?),\s*"([A-Za-z0-9_]+)"\);')
PARAM2 = re.compile(r'\.b\(([^;]*?),\s*([A-Za-z0-9_.]*[A-Z][A-Za-z0-9]*\.(?:[A-Z][A-Z0-9_]+|MtcConf\w+))\);')
MODE = re.compile(r'f12183d = (\d)')
RESP = re.compile(r'f12177e = ([\w.]+)\.class')
out = {}
for dp, _, fs in os.walk(root):
    for f in fs:
        if not f.endswith('.java'): continue
        p = os.path.join(dp, f)
        try: lines = open(p, encoding='utf-8', errors='replace').read().split('\n')
        except Exception: continue
        for i, l in enumerate(lines):
            m = EP.search(l)
            if not m: continue
            ep = m.group(1)
            win = []
            for l2 in lines[i+1:i+45]:
                if EP.search(l2): break
                win.append(l2)
            w = '\n'.join(win)
            params = [(k, v.strip()[:60]) for v, k in PARAM.findall(w)] + [(k, v.strip()[:60]) for v, k in PARAM2.findall(w)]
            mode = MODE.search(w); resp = RESP.search(w)
            e = out.setdefault(ep, {'where': [], 'params': {}, 'mode': set(), 'resp': set()})
            e['where'].append(p.replace(root + '/', '') + ':' + str(i+1))
            for k, v in params: e['params'].setdefault(k, v)
            e['mode'].add({'0':'GET','1':'POST','2':'MULTIPART'}[mode.group(1)] if mode else 'POST(default)')
            if resp: e['resp'].add(resp.group(1))
for ep in sorted(out):
    e = out[ep]
    print(f"{ep:32} {'/'.join(sorted(e['mode']))}")
    print(f"    params: {', '.join(k + '=' + v for k, v in e['params'].items())}")
    print(f"    resp:   {', '.join(sorted(e['resp']))}   @ {e['where'][0]}")
