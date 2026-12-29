"""Compare jq 1.7.1 file literals both at top level and inside containers."""
import json
import sys
import tempfile

from jq_decimals import run
from hashlib import sha256
from pathlib import Path


def inputs():
    for token in ('1.', '-2.', '-0.', '+1', '+1.', '+0.5', '+.5', '1.e2', '+1e3',
                   '+001', '.5', '-.5', '0.0', '00.20', '1', 'true', 'false', 'null', 'true1', 'nullfoo', 'fl', 'nope', '1e', '1-3', '1true',
                  '1e2false', '+', '-.', '..', '--1', '++1', '+-1', '1..', '1.2.'):
        for fmt in ('{}', '[{}]', '{{"k":{}}}', '"雪🌲"\n[1,{} ]'):
            yield fmt.format(token).encode()
    for v in ('[1,]', '{"a":1,}', '{"a"', '{"a":}', '[1 2]', '1]', 'true,', ']', '}', ',', ':', '{1:2}', '[1}', '[,]', '[true false]',
               '[1 []]', '[1 "b"]', '{"a":2 "b":1}', '{"x",1}', '{"雪":1,"x":}', '["雪🌲",]', '[{"key":2,}]'):
        yield v.encode()


def check(ref, app, out):
    rows=[]
    with tempfile.TemporaryDirectory() as t:
        for source in inputs():
            (Path(t)/'input').write_bytes(source)
            a, b = run(ref, t), run(app, t)
            if not ((a[0] == 0 and a[1] and not a[2]) or (a[0] == 2 and not a[1] and a[2])):
                raise ValueError((source, a))
            if a != b:
                print(source, a, b)
            rows.append(dict(data=source.hex(), codes=[a[0], b[0]],
                             stdout=[sha256(r[1]).hexdigest() for r in (a, b)],
                             stderr=[sha256(r[2]).hexdigest() for r in (a, b)], exact=a == b))
    if len(rows) != 158 or len({r["data"] for r in rows}) != 158:
        raise ValueError("incomplete container cases")
    out.write_text(json.dumps(rows,indent=2)+'\n')
    print('literals',sum(r['exact'] for r in rows),'/',len(rows))
    return int(not all(r['exact'] for r in rows))


if __name__ == '__main__':
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
