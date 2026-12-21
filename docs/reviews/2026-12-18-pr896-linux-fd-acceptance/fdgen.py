"""Per-generation socket fd checker for strace -f output.

Each socket/accept/accept4 success opens a new generation of that fd number.
A generation passes when exactly one close() returns 0 for it, no close fails,
no other close lands on it, and no dup* duplicates it. Prints JSON.
"""
import json, re, sys

pat = re.compile(r'^(?:\[pid\s+\d+\]\s+|\d+\s+)?(\w+)\((.*)\)\s+=\s+(-?\d+)(.*)$')
gens = []          # every generation in order of creation
live = {}          # fd -> generation currently open
order = []         # (event, gen index) sequence of successful closes
problems = []
for raw in open(sys.argv[1]):
    m = pat.match(raw.strip())
    if not m:
        continue
    call, args, ret, rest = m.group(1), m.group(2), int(m.group(3)), m.group(4)
    if call in ('socket', 'accept', 'accept4'):
        if ret >= 0:
            if ret in live:
                problems.append(f'{call} returned fd {ret} still open as gen {live[ret]["id"]}')
            g = {'id': len(gens), 'kind': 'accept' if call != 'socket' else 'socket', 'fd': ret,
                 'closes_ok': 0, 'closes_failed': 0}
            gens.append(g)
            live[ret] = g
    elif call == 'close':
        fd = int(args.split(',')[0])
        g = live.get(fd)
        if g is None:
            if any(x['fd'] == fd for x in gens):
                problems.append(f'close({fd})={ret}{rest} after its socket generation was already closed')
            continue
        if ret == 0:
            g['closes_ok'] += 1
            order.append(g['id'])
            del live[fd]
        else:
            g['closes_failed'] += 1
            problems.append(f'close({fd})={ret}{rest} on gen {g["id"]}')
            del live[fd]
    elif call in ('dup', 'dup2', 'dup3') or (call == 'fcntl' and 'F_DUPFD' in args):
        fd = int(args.split(',')[0])
        if fd in live:
            problems.append(f'{call}({args}) duplicates socket gen {live[fd]["id"]}')
        if call in ('dup2', 'dup3'):
            target = int(args.split(',')[1])
            if target in live and ret >= 0:
                problems.append(f'{call} overwrote socket gen {live[target]["id"]}')
for g in gens:
    if g['closes_ok'] != 1:
        problems.append(f'gen {g["id"]} (fd {g["fd"]}, {g["kind"]}) closed ok {g["closes_ok"]} times')
print(json.dumps({
    'generations': len(gens),
    'sockets': sum(1 for g in gens if g['kind'] == 'socket'),
    'accepts': sum(1 for g in gens if g['kind'] == 'accept'),
    'leaks': sum(1 for g in gens if g['closes_ok'] == 0),
    'problems': problems,
    'kinds': [g['kind'] for g in gens],
    'close_order': order,
}))
