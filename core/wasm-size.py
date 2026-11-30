# Размер zc_core.wasm по функциям: python core/wasm-size.py [файл] [сколько]
# Имена функций есть только в сборке без strip:
#   CARGO_PROFILE_RELEASE_STRIP=false cargo build --release --target wasm32-unknown-unknown
# (файл тогда core/target/wasm32-unknown-unknown/release/zc_core.wasm).
# Сначала печатает секции, потом самые крупные функции.
import sys
f = sys.argv[1] if len(sys.argv) > 1 else 'core/target/wasm32-unknown-unknown/release/zc_core.wasm'
top = int(sys.argv[2]) if len(sys.argv) > 2 else 25
d = open(f, 'rb').read()
def leb(i):
    r = s = 0
    while True:
        b = d[i]; i += 1; r |= (b & 0x7f) << s; s += 7
        if b < 0x80: return r, i
SEC = {0:'custom',1:'type',2:'import',3:'func',4:'table',5:'memory',6:'global',7:'export',8:'start',9:'elem',10:'code',11:'data',12:'datacount'}
i = 8; nimp = 0; sizes = []; names = {}
while i < len(d):
    sid = d[i]; n, j = leb(i + 1); end = j + n; extra = ''
    if sid == 2:
        c, k = leb(j)
        for _ in range(c):
            l, k = leb(k); k += l; l, k = leb(k); k += l; kind = d[k]; k += 1
            if kind == 0: _, k = leb(k); nimp += 1
            else: break
    elif sid == 10:
        c, k = leb(j)
        for fi in range(c):
            l, k2 = leb(k); sizes.append((l, nimp + fi)); k = k2 + l
    elif sid == 0:
        ln, k = leb(j); extra = d[k:k+ln].decode(); k += ln
        if extra == 'name':
            while k < end:
                sub = d[k]; sl, k = leb(k + 1); se = k + sl
                if sub == 1:
                    c, q = leb(k)
                    for _ in range(c):
                        idx, q = leb(q); l, q = leb(q); names[idx] = d[q:q+l].decode('utf8', 'replace'); q += l
                k = se
    print(f'{SEC.get(sid, sid):>9} {extra:<16} {n}')
    i = end
print('    total', len(d))
sizes.sort(reverse=True)
for l, fi in sizes[:top]: print(f'{l:>7}  {names.get(fi, fi)}')
