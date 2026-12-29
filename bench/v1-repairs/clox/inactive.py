"""Compare scalar stack reuse in live and recorded clox sessions.

Usage: python3 -B inactive.py REFERENCE LIVE REPLAY OUTPUT
Object invalidation controls never invoke C with an inactive object.
"""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile

from captures import run


def cases():
    failed = 'var f;\n{var a=1;var x=4;fun g(){print x;}f=g;print no;}\n'
    def reuse(expression):
        return '{var k=8;var t=' + expression + ';}\n'
    for label, value in [('fraction', '-2.5'), ('true', 'true'), ('false', 'false'), ('nil', 'nil')]:
        yield label, failed + reuse(value) + 'f();\n', value, True
    for label, body, expected in [
        ('written', '{var k=8;var t=9;t=17;}\n', '17'),
        ('recent', reuse('9') + reuse('11'), '11'),
        ('nested', '{var k=8;{var t=20;}}\n', '20'),
        ('shallow', reuse('9') + 'print 3;\n', '3\n> 9'),
        ('operand', reuse('9') + 'print 1+12;\n', '13\n> 12'),
        ('call', 'fun h(t){}\nh(22);\n', '22'),
        ('repeat', reuse('9') + 'f();\n', '9\n> nil'),
    ]:
        yield label, failed + body + 'f();\n', expected, True
    yield 'closed', failed.replace('print no;}', '}print no;') + reuse('9') + 'f();\n', '4', True
    yield 'active', failed + reuse('9') + '{var a=1;var b=8;f();}\n', '8', True
    yield 'assign', failed.replace('print x;', 'x=11;print x;') + reuse('9') + 'f();\n', '11', True
    # The source loop can omit the condition. Only an explicit true
    # pushes a boolean onto the operand stack in clox.
    for label, condition in [('omitted', ''), ('explicit', 'true')]:
        loop = 'for(;'+condition+';){print x;return;}'
        for suffix, body, value in [('initial', '', '4'), ('reused', reuse('9'), '9')]:
            source = failed.replace('print x;', loop) + body + 'f();\n'
            yield label+'/'+suffix, source, 'true' if condition else value, True
    # Parser node 0 is an explicit nil. It is not an omitted condition.
    for label, loop in [('nil/while', 'while(nil)'), ('nil/for', 'for(;nil;)'),
                        ('nil/group', 'for(;(nil);)'), ('false/while', 'while(false)')]:
        body = loop + '{print 1;return;}print 2;'
        yield label, failed.replace('print x;', body) + 'f();\n', '2', True
    yield 'invalid-parent', failed + reuse('9') + 'var P=1;class C<P{}\nf();\n', '4', False
    # A method declaration temporarily pushes an object above the class.
    # Check invalidation only on the safe path, never dereference it in C.
    yield 'method', failed + reuse('9') + 'class C{m(){}}\nf();\n', '4', False
    for label, value in [('text', '"unused"'), ('instance', 'C()'), ('closure', 'f')]:
        yield label, 'class C{}\n' + failed + reuse('9') + reuse(value) + 'f();\n', '4', False


def digest(file):
    return sha256(file.read_bytes()).hexdigest()


def check(reference, live, replay, output):
    binaries = [reference, live, replay]
    hashes = list(map(digest, binaries))
    if len(set(hashes)) != 3:
        raise ValueError('need three distinct executables')
    rows = {}
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        path = Path(tmp) / 'recording'
        for name, source, text, compare in cases():
            data = source.encode()
            path.write_bytes(data)
            expected = (0, '> ' * (source.count('\n')-text.count('\n')) + text + '\n> \n',
                        "Undefined variable 'no'.\n[line 1] in script\n")
            if name == 'invalid-parent':
                expected = (*expected[:2], expected[2]+'Superclass must be a class.\n[line 1] in script\n')
            ref = run(reference, data) if compare else None
            if compare and ref != expected:
                raise ValueError((name, ref, expected))
            actual = run(live, data)
            recorded = run(replay, b'', path)
            if path.read_bytes() != data or name in rows:
                raise ValueError(name)
            rows[name] = dict(input=sha256(data).hexdigest(), reference=ref, expected=expected,
                              live=actual, replay=recorded, match=actual == recorded == expected)
    if len(rows) != 27 or hashes != list(map(digest, binaries)):
        raise ValueError("coverage or executable changed")
    failures = [name for name, row in rows.items() if not row["match"]]
    print('inactive', len(rows)-len(failures), '/', len(rows), failures)
    with output.open('x') as stream:
        json.dump(dict(binaries=hashes, driver=digest(Path(__file__)), cases=rows), stream, indent=2)
        stream.write('\n')
    return int(bool(failures))


if __name__ == '__main__':
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
