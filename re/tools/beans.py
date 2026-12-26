import os, re, sys
root = sys.argv[1]; names = sys.argv[2:]
idx = {}
for dp, _, fs in os.walk(root):
    for f in fs:
        if f.endswith('.java'): idx.setdefault(f[:-5], []).append(os.path.join(dp, f))
consts = {}
def const(expr, src):
    m = re.search(r'(?:public |private |protected )?static final String ' + re.escape(expr.split('.')[-1]) + r' = "([^"]*)"', src)
    if m: return m.group(1)
    cls = expr.split('.')[-2] if '.' in expr else None
    for p in idx.get(cls, []):
        m = re.search(r'static final String ' + re.escape(expr.split('.')[-1]) + r' = "([^"]*)"', open(p, errors='replace').read())
        if m: return m.group(1)
    return expr
seen = set()
def dump(n, depth=0):
    if n in seen or n not in idx: return
    seen.add(n)
    for p in idx[n]:
        src = open(p, errors='replace').read()
        if 'n9.b' not in src and '@b(' not in src: continue
        ext = re.search(r'class ' + n + r'\b[^{]*?extends ([\w.]+)', src)
        print('  ' * depth + f'## {n}' + (f'  (extends {ext.group(1)})' if ext else '') + f'  [{p.replace(root + "/", "")}]')
        nested = []
        for m in re.finditer(r'@(?:n9\.)?b\((?:value = )?("[^"]*"|[\w.]+)[^)]*\)\s*\n\s*(?:private|public|protected)?\s*(?:final )?([\w.<>, \[\]]+?)\s+(\w+)\s*[;=]', src):
            key = m.group(1).strip('"') if m.group(1).startswith('"') else const(m.group(1), src)
            typ = m.group(2)
            print('  ' * depth + f'   {key}: {typ}')
            for t in re.findall(r'\b([A-Z]\w+)\b', typ):
                if t not in ('String', 'List', 'ArrayList', 'Integer', 'Long', 'Double', 'Float', 'Boolean', 'Map', 'HashMap', 'Object'): nested.append(t)
        inner = re.findall(r'(?:public|private) static (?:final )?class (\w+)', src)
        for t in nested + inner: dump(t, depth + 1)
for n in names: dump(n)
