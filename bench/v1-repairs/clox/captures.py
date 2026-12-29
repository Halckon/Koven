"""Compare open and closed clox captures after a REPL runtime error."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def cases():
    yield 'normal/global', 'var callee=42; fun g(){print callee; callee=8;} g(); print callee;\n'
    yield 'normal/parameter', 'fun g(callee){print callee;} g(17);\n'
    yield 'normal/closed', 'fun f(){var callee=6;fun g(){print callee;}return g;} f()();\n'

    yield 'open/temp-read','var f;\n{var a=1;var x=4;fun g(){print 7+x;}f=g;print no;}\nf();\n'
    yield 'open/temp-write','var f;\n{var a=1;var x=4;fun g(){print 7+(x=5);}f=g;print no;}\nf();\n'
    yield 'open/operand-write', 'var f;\n{var x=42;fun g(){x=9;return 1;}f=g; print no;}\nprint 2+f();\n'
    yield 'open/arg-write', 'var f;\n{var x=42;var y=43;fun g(){y=9;return 1;}f=g; print no;}\nfun h(a,b){print a;} h(2,f());\n'
    yield 'open/overwrite', 'var f;\n{var x=42;fun g(){print x;}f=g; print no;}\n{var a=1; print no;}\n{var b=9; f();}\n'
    yield 'closed/returned','var f;\nfun ok(){ {var a=4; fun read(){print a;} return read;} } f=ok(); print no;\nf();\n'
    for stage,stmt in [('closed','} print no;'),('open','print no;}')]:
        for label, call in [('direct','f();'),('shifted','{var other=7; f();}'),('shift2','{var a="ok"; var b=8; f();}'),('binary','print 12+f();'),('repeat','f(); f();'),('nested','{var a=3;{ var b=4;f();}}'),('class','class C {m(){ f(); }} C().m();')]:
            yield stage+'/'+label, 'var f;\n{var x=42; fun g(){print x;} f=g; '+stmt+'\n'+call+'\n'
    yield 'open/parameter','var f;\nfun bad(a){fun g(y){print a;} f=g;print no;} bad(42);\nf(9);\n'
    yield 'open/innermost','var f;\n{var x=42;{fun g(){print x;} f=g;}print no;}\nf();\n'
    yield 'open/set','var f;\n{var x=42;fun g(){x=9;print x;}f=g; print no;}\n{var n=7; f();print n;}\n'
    yield 'open/subblock','var f;\n{var x=3;{var y=4;fun g(){print x;print y;}f=g; print no;}}\n{var a=7;var b=8; f();}\n'
    yield 'open/rebind','var f;\n{var x=3;fun g(){print x;}f=g;print no;}\n{var a=7;a=10; f();}\n'
    yield 'closed/previous','var f;\nfun good(x){fun g(){print x;} return g;} f=good(42);print no;\nf();\n'
    yield 'open/inactive','var f;\n{var x=3;var y=4;fun g(){print y;}f=g; print no;}\nf();\n'
    yield 'open/split','var f;var g;\n{var x=3;fun a(){print x;}f=a;{var y=4;fun b(){print y;}g=b;} print no;}\n{var v=6;f();g();}\n'
    yield "inactive/reused", 'var f;\n{var a=1;var x=4;fun g(){print x;}f=g;print no;}\n{var k=8;var t=9;}\nf();\n'


def run(app, data, recording=None):
    args = [app] if recording is None else [app, recording]
    proc = subprocess.run(args, input=data, capture_output=True, timeout=5)
    return proc.returncode, proc.stdout.decode(), proc.stderr.decode()


def check(reference, live, replay, output):
    rows = {}
    failures = []
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        path = Path(temp) / "recording"
        for name, source in cases():
            data = source.encode()
            path.write_bytes(data)
            ref = run(reference, data)
            actual = run(live, data)
            recorded = run(replay, b"", path)
            expected_error = not name.startswith("normal/")
            if name in rows or ref[0] or expected_error != ("Undefined variable 'no'." in ref[2]):
                raise ValueError((name, ref))
            if actual != recorded or path.read_bytes() != data:
                raise ValueError((name, actual, recorded))
            # An unoccupied slot can contain an old value. The rewrite
            # deliberately falls back to the original captured binding.
            if name == "inactive/reused":
                if ref[1] != "> > > > 9\n> \n" or actual != (0, "> > > > 4\n> \n", ref[2]):
                    failures.append(name)
            elif actual != ref:
                failures.append(name)
            rows[name] = dict(input=sha256(data).hexdigest(), reference=ref,
                              live=actual, replay=recorded, match=actual == ref)
    output.write_text(json.dumps(rows, sort_keys=True, indent=2)+"\n")
    print("captures", sum(row["match"] for row in rows.values()), "/", len(rows))
    if len(rows) != 32 or failures:
        raise ValueError(("capture differences", failures))


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
