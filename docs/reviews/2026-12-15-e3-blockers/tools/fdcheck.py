import re, sys
open_fds = {}; res = []; total_close = 0; notes = []
pat = re.compile(r'^(?:\[pid\s+\d+\]\s+|\d+\s+)?(\w+)\((.*)\)\s+=\s+(-?\d+)(.*)$')
for line in open(sys.argv[1]):
    m = pat.match(line.strip())
    if not m: continue
    call, args, ret, rest = m.group(1), m.group(2), int(m.group(3)), m.group(4)
    if call in ('socket','accept','accept4') and ret >= 0:
        r = {'kind': call, 'fd': ret, 'closes': 0}; res.append(r); open_fds[ret] = r
    elif call == 'close':
        total_close += 1
        fd = int(args.split(',')[0])
        if fd in open_fds:
            r = open_fds.pop(fd); r['closes'] += 1
            if ret != 0: notes.append(f'close({fd})={ret}{rest}')
        elif any(r['fd']==fd for r in res):
            notes.append(f'close({fd}) on already-closed socket fd ={ret}{rest}')
socks = len(res)
dist = {}
for r in res: dist[r['closes']] = dist.get(r['closes'],0)+1
leaks = [r for r in res if r['closes']==0]
print(f"sockets={socks} (socket={sum(1 for r in res if r['kind']=='socket')}, accept={sum(1 for r in res if r['kind']!='socket')}) close_calls_total={total_close} per-socket-close-dist={dist} leaks={len(leaks)} notes={notes[:5]}")
