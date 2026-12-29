"""Check clox REPL recovery and selected C interpreter scripts byte for byte."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
import sys

from corpora import lox_golden


REPL = {
    'eof': b'',
    'last': b'print 7;',
    'syntax': b'var x = 1;\nvar bad = ;\nprint x;\n',
    'closure': b'fun counter(){ var a=0; fun next(){a=a+1;print a;}return next;}\nvar c=counter();\nc();\nc();\n',
    'undefined': b'var x=1;\nx=2;print y; x=3;\nprint x;\n',
    'method': b'class Counter {init(){this.a=0;}next(){this.a=this.a+1;print this.a;}}\nvar m=Counter().next;\nm();\nprint nil.nope;\nm();\n',
    'loop': b'var i=0;\nwhile(i<5) {i=i+1; if(i==2) print missing;}\nprint i;\n',
    'call': b'fun f(){print "f"; return 1+"a";}\nfun g(){f(); print 0;}\ng();\nprint 9;\n',
    'arity': b'fun f(n){print n;}\nf();\nf(4);\n',
    'stack': b'fun f(){f();}\nf();\nprint 3;\n',
    'side': b'var n=0;\nfun bad(){n=n+1;print ghost;}\nvar x=bad();\nprint n;\nprint x;\nprint 3;\n',
    'scanner': b'var n=42;\n@\nprint n;\n',
    'unterminated': b'print "abc\nprint 5;\n',
    'mixed': b'print 1; @;print 2;\nprint 3;\n',
    'invoke': b'fun arg(){print 17;}\nnil.foo(arg());\nprint 1;\n',
    'shadow': b'class Foo{f(a){print 1;}}\nfun g(a){print 2;}\nvar x=Foo();\nx.f(x.f=g);\n',
    'super': b'class A {}\nclass B < A { f(){super.unknown(printArg());} }\nfun printArg(){print 22;}\nB().f();\nprint 18;\n',
    'bound': b'class Foo{f(a){print 1;}}\nfun g(a){print 2;}\nvar x=Foo();\n(x.f)(x.f=g);\n',
    'nil-call': b'var n=0;\nnil.nope(n=2);\nprint n;\n',
    'block': b'var n=1;\n{var n=2; print x;}\nprint n;\n',
    'initializer': b'class C{init(){this.x=missing;}}\nC();\nvar missing=17;\nprint C().x;\n',
    'prior-closure': b'fun maker(){var n=0;fun f(){n=n+1;print n;print missing;}return f;}\nvar c=maker();\nc();\nvar missing=9;\nc();\n',
    'repeated': b'@ @ @\nprint 1;\n# # #\nprint 2;\n',
    'multi-error': b'var n=3;\nvar n=; print ;\nprint n;\n',
    'nul': b'print 1;\x00print 2;\nprint 3;\n',
    'long': b' '*1023+b'print 7;\n',
    "short-lf": b" "*1022+b"\nprint 9;\n",
    "boundary": b" "*1023+b"\nprint 9;\n",
    "comment": b"//"+b"c"*1021+b"print 7;\n",
    "two-blocks": b"var x=1;".ljust(1023)+b"x=x+1;".ljust(1023)+b"print x;\n",
    "recovery": b"print ghost;".ljust(1023)+b"print 3;\n",
    "lexical": b"print \"a".ljust(1023)+b"print 1;\n",
    "unicode": 'print "中文";'.encode().ljust(1023)+b"print 7;\n",
    "unicode-split": b"//"+b" "*1020+'中'.encode()+b"print 7;\nprint 8;\n",
    "unicode-string-split": b'print "'+b" "*1015+'中'.encode()+b'";\nprint 8;\n',
    "nul-block": b"print 2;\x00print 3;".ljust(1023)+b"print 4;\n",
    "last-lf": b"print 2\n",
    "late-global": b'var x = "old";\nfun f(){print x;}\nvar x = "new";\nf();\n',
    "initializer-escape": b'var x;\nclass A { init(){x=this;this.a=1;print unknown;} }\nA();\nprint x.a;\n',
    "super-capture": b'class A { f(){print 1;} }\nclass B < A{ f(){super.f();} }\nvar b=B();\nclass A { f(){print 2;} }\nb.f();\n',
    "rollback": b'var n=8;\nn=3; print ;\nprint n;\n',
    "redefine": b'var x=8;\nvar x = bad;\nprint x;\n',
    "closure-stack": b'var n=0;\nfun f(){n=n+1;f();}\nf();\nprint n;\n',
    "hidden-call": b'fun arg(){print 8;}\nfalse and arg();\ntrue or arg();\nprint 4;\n',
    "compile-recovery": b'fun bad(a,a){print 0;}\nfun good(a){print a;}\ngood(3);\n',
}

# The input API loses the distinction between LF, CRLF and no terminator.
LIMITS = {
    'missing-eof': b'print 2',
    "last-unterminated": b'print "x',
    "eof-boundary": b"print 1;".ljust(1023),
    "crlf-boundary": b"print 1;".ljust(1022)+b"\r\n",
}

# In these upstream fixtures each physical line is a complete REPL input.
REPL_FILES = """assignment/global variable/redefine_global variable/use_global_in_initializer
variable/uninitialized logical_operator/and_truth logical_operator/or_truth""".split()

SCRIPTS = '''operator/add operator/add_bool_nil operator/negate_nonnum operator/multiply_num_nonnum operator/equals_method
closure/assign_to_closure closure/nested_closure closure/reuse_closure_slot closure/close_over_method_parameter
limit/stack_overflow method/extra_arguments method/missing_arguments method/not_found
super/closure super/bound_method super/no_superclass_method super/extra_arguments
field/get_on_nil field/set_on_num field/set_evaluation_order field/call_function_field field/call_nonfunction_field
constructor/default_arguments constructor/arguments constructor/return_value inheritance/inherit_from_number
return/after_while return/in_function call/bool string/unterminated string/multiline string/error_after_multiline
variable/undefined_global variable/undefined_local variable/use_local_in_initializer
block/empty block/scope for/closure_in_body for/return_closure for/return_inside for/scope for/syntax
while/closure_in_body while/return_closure while/return_inside while/syntax
if/dangling_else if/else if/if if/truth'''.split()
# Include upstream limits and the declarations affected by the new VM stack.
SCRIPT_DIRS = ("super", "method", "class", "assignment", "limit", "closure", "function", "call", "return")


MULTILINE = {
    'unary': 'print -\n"oops";',
    'binary': 'print 1 +\n"oops";',
    'nested': 'print 1 +\n("oops"\n);',
    'assign': 'missing =\n"oops";',
    'field': 'nil.\ninvalid;',
    'field-set': 'nil.invalid =\n2;',
    'base': 'class A\n<\nNil {}',
    'bad-parent': 'var B = 0;\nclass A\n<\nB {}',
    'super': 'class A {} class B < A { f(){print super.\nx;} } B().f();',
    'callee': 'fun test(){print 1 /\n"bad";}\ntest(\n);',
    'method': 'class A { 123(){} }',
    'for': 'for( ){}',
    'while': 'while( ){}',
    'var': 'var ;',
    'fn': 'fun (){}',
    'bad-id': 'print this;',
    'fn-invoke': 'fun arg(){ print 1; }\nnil.f(\narg()\n);',
    'multi': 'if (1) print\n 3 +\n"oops";',
    'for-open': 'for false print 2;',
    'while-open': 'while false print 2;',
    'for-close': 'for (;; 1 print 1;',
    'while-close': 'while (true print 1;',
}

MORE_REPL = {
    'bad-parent': 'var B=0;\nclass A < B {}\nprint A;\n',
    'undefined-parent': 'class A < B {}\nprint A;\n',
    'old-parent': 'var A=3;\nclass A < B {}\nprint A;\n',
    'bad-method': 'class T { 1(){} }\nprint 1;\n',
    'bad-for': 'for (var i = 0 i < 5; i=i+1) print i;\nprint 1;\n',
    'no-base': 'class C < Ghost { f(){print 1;} }\nprint C();\nC().f();\n',
    'bad-base': 'var A=1;\nvar B=2;\nclass B < A {}\nprint B;\n',
}

for name, expr in [
    ('left','f(n-1)'+'+1'*28),
    ('right','1+('*28+'f(n-1)'+')'*28),
    ('group','('*28+'f(n-1)'+')'*28),
    ('not','!'*28+'f(n-1)'),
    ('nested-call','id('*28+'f(n-1)'+')'*28),
    ('set','x='*28+'f(n-1)')]:
    MORE_REPL[name]='fun id(y){return y;} var x;\nfun f(n){if(n==0)return 1;return '+expr+';}\nprint f(60);\nprint 9;\n'
MORE_REPL['overflow']='fun f(){return '+'!'*28+'f();}\nf();\nprint 9;\n'
for label,body in [
    ('blocks','{'*24+'return f(n-1);'+'}'*24),
    ('if-chain','if(true)'*30+'return f(n-1);'),
    ('loops','while(true)'*30+'return f(n-1);'),
]:
    MORE_REPL[label]='fun f(n){if(n==0)return 1; '+body+'}\nprint f(60);\nprint 9;\n'
MORE_REPL['unwind']='var n=7;\n'+'{'*32+'var n=3; print bad;'+'}'*32+'\nprint n;\n'
MORE_REPL['return-for']='var n=0;\nfun f(){for(var i=0;i<3;n=n+1){if(true)return 5;}}\nprint f();\nprint n;\n'
REPL.update({name: text.encode() for name, text in MORE_REPL.items()})
# clox resets open upvalues on runtime errors. Keep a safe environment
# instead of reading a stale stack slot, but track the observable difference.
OPEN_CAPTURE = b'var f;\n{var x=42; fun g(){print x;} f=g; print no;}\nf();\n'


def byte_cases():
    markers = ''.join(chr(0x10fe00 + i) for i in range(128, 256)).encode()
    high = bytes(range(128, 256))
    yield 'print/all', b'print "' + bytes(range(1, 256)).replace(b'"', b'') + b'";'
    yield 'print/markers', b'print "' + markers + b'";'
    yield 'print/mixed', b'print "' + markers + high + b'";'
    yield 'print/lines', b'print "a\r\nb\xff\n\x80"; print 1; print "\xed\xa0\x80";'
    yield 'print/closure', b'fun f(x){ fun g(y){return x+y;} return g;} print f("\xff")("\x80");'
    yield 'print/class', b'class A {init(x){this.x=x;}} var a=A("\xff"); print a.x+"\x81";'
    yield 'compare/mixed', b'print "' + markers + b'" == "' + high + b'";'
    yield 'compare/invalid', b'print "\xff"=="\xfe"; print "\xff"=="\xef\xbf\xbd"; print "\xff"=="\xff";'
    for label, scalar in [('two', 'é'), ('three', '文'), ('four', '😀'), ('marker', '\U0010feff')]:
        raw = scalar.encode()
        for i in range(1, len(raw)):
            yield f'concat/{label}-{i}', (b'var x="' + raw[:i] + b'"+"' + raw[i:] +
                                         b'"; print x=="' + raw + b'"; print x;')
    yield 'comment/high', b'//' + high + b'\r\nprint 42; //\xff'
    yield 'comment/no-lf', b'//\xff\rprint 1;'
    yield 'nul/empty', b'\0\xffprint 1;'
    yield 'nul/prefix', b'print 2;\0\xff'
    yield 'nul/raw', b'print "\xff";\0print "\x80";'
    yield 'nul/comment', b'print 3; //\xff\0\nprint 4;'
    yield 'nul/string', b'print "a\n\xff\0";'
    yield 'error/at-token', b'var "\xff" = 1;'
    yield 'error/mixed', b'var "' + markers + b'\x80" = 1;'
    yield 'error/valid', b'var "' + markers + b'" = 1;'
    yield 'error/unexpected', b'\xff;\nprint 4;\n\x80;'
    yield 'error/runtime', b'print "\xff";\nprint missing;'
    yield 'error/type', b'print "\xc3"+1;'


def slots():
    # Each intervening closure needs a slot for forwarded captures as well.
    def decl(prefix, n):
        return "".join(f"var {prefix}{i};" for i in range(n))

    def read(prefix, n):
        return "".join(f"{prefix}{i};" for i in range(n))

    yield "error-order", "1;"*255+"class A < A {}"
    for n in (253, 254):
        yield f"super-local-{n}", ("class A{} {" + decl("a", n) + "class B < A{} print B;}")
        yield f"forwarded-{n}", ("{var x;var y;var z;fun f(){" + decl("a", n) +
                                 "fun g(){x;y;z;fun h(){" + read("a", n) + "}}}}")
    for n in (255, 256):
        # The method closes over 254 outer locals plus one or two from f.
        prefix = ("class A {g(){}} {" + decl("a", 254) + "fun f(){var x;var y;class B < A {m(){")
        uses = read("a", 254)+"x;" + ("y;" if n == 256 else "")
        for name, access in (("super-call", "super.g();"), ("super-value", "super.g;"),
                             ("nested-this", "this;")):
            text = ("fun h(){"+uses+access+"}") if name == "nested-this" else uses+access
            yield f"{name}-{n}", prefix+text+"}}}}"
    yield "siblings", ("{var x;fun a(){x;x;}fun b(){x;x;}a();b();print x;}")


def constants():
    # clox uses one-byte constant indices. Names, class lookups and
    # closure creation consume slots in the enclosing function.
    limits = {
        "closure": (128, "fun f(){}"),
        "class": (128, "class C {}"),
        "method": (127, "m(){}"),
        "derived": (63, "class C < A {}"),
        "local-class": (256, None),
        "local-fun": (255, None),
        "super": (256, "super.m;"),
    }
    for name, (count, unit) in limits.items():
        for n in (count, count+1):
            if name == "local-class":
                text = "".join("{class C {}}" for _ in range(n))
            elif name == "local-fun":
                text = "1;" + "{fun f(){}}"*n
            elif name == "method":
                text = "class C {" + unit*n + "}"
            elif name == "derived":
                text = "class A {}1;1;" + unit*n
            elif name == "super":
                text = "class A {}class C < A {f(){" + unit*n + "}}"
            else:
                text = unit*n
            yield f"{name}-{n}", text
    yield "closing-brace", "1;"*255+"fun f(){\n}"
    yield "method-name", "1;"*254+"class C {\nm(){}}"
    yield "nested", "1;"*254+"fun f(){"+"1;"*256+"}1;"


def run(exe, args, data):
    r = subprocess.run([exe, *args], input=data, capture_output=True, timeout=5)
    return r.returncode, r.stdout, r.stderr


def signature(result):
    status, out, err = result
    return [status, sha256(out).hexdigest(), sha256(err).hexdigest()]


def main(up, candidate, output):
    ref = up / "bin/clox"
    records = {}
    failures = []

    def check(key, args=(), data=b"", *, golden=False, limit=False, status=None):
        if key in records:
            raise ValueError(("duplicate clox case", key))
        original = run(ref, args, b"" if args else data)
        actual = run(candidate, args, b"" if args else data)
        if original[0] < 0 or (status is not None and original[0] != status):
            raise ValueError(("invalid clox status", key, original))
        if golden and not lox_golden(data, original):
            raise ValueError(("invalid clox reference", key))
        if not args and original[0] != 0:
            raise ValueError(("reference REPL terminated", key))
        if limit and original != actual:
            # A known mismatch may only differ in its recorded stream.
            if key in ("limits/missing-eof", "limits/last-unterminated"):
                expected = (0, original[1], original[2].replace(b"[line 1]", b"[line 2]"))
            elif key.startswith("encoding/"):
                expected = (1, b"> ", b"error: stdin.readLine: line is not valid UTF-8\n")
            elif key == "capture/open":
                expected = (0, b"> > > 42\n> \n", original[2])
            elif key == "limits/eof-boundary":
                expected = (0, b"> 1\n> > \n", b"")
            elif key == "limits/crlf-boundary":
                expected = (0, b"> 1\n> \n", b"")
            else:
                raise ValueError(key)
            if actual != expected:
                failures.append(key)
        elif original != actual:
            failures.append(key)
        records[key] = {"input": sha256(data).hexdigest(),
                        "reference": signature(original), "candidate": signature(actual),
                        "match": original == actual}

    for name, data in REPL.items():
        check("repl/" + name, data=data)
    check("capture/open", data=OPEN_CAPTURE, limit=True)
    check("encoding/literal", data=b'print "\xff";\nprint 3;\n', limit=True)
    check("encoding/comment", data=b'//\xfe\nprint 2;\n', limit=True)
    with tempfile.TemporaryDirectory() as work:
        path = Path(work)/"trace.lox"
        for name, source in MULTILINE.items():
            path.write_text(source)
            check("trace/" + name, [path], source.encode())
        for name, source in slots():
            path.write_text(source)
            check("slots/" + name, [path], source.encode())
        for name, source in constants():
            path.write_text(source)
            check("constants/" + name, [path], source.encode())
        for name, data in byte_cases():
            path.write_bytes(data)
            status = 0
            if name in ("error/runtime", "error/type"):
                status = 70
            elif name.startswith("error/") or name == "nul/string":
                status = 65
            check("bytes/" + name, [path], data, status=status)
    for name in REPL_FILES:
        path = up / "craftinginterpreters/test" / (name + ".lox")
        check("upstream-repl/" + name, data=path.read_bytes())
    for name, data in LIMITS.items():
        check("limits/" + name, data=data, limit=True)
    test = up / "craftinginterpreters/test"
    selected = {test / (name + ".lox") for name in SCRIPTS}
    for folder in SCRIPT_DIRS:
        selected.update((test / folder).glob("*.lox"))
    if len(selected) != 125:
        raise ValueError("incomplete upstream file inventory")
    for path in sorted(selected):
        name = path.relative_to(test).with_suffix("").as_posix()
        check("script/" + name, [path], path.read_bytes(), golden=True)
    check("cli/usage", ["a", "b"], status=64)
    missing = "__missing_clox_probe__.lox"
    if os.path.lexists(missing):
        raise ValueError("missing-file control already exists")
    check("cli/missing", [missing], status=74)
    if len(records) != 285:
        raise ValueError(("unexpected case count", len(records)))
    output.write_text(json.dumps(records, sort_keys=True, indent=2) + "\n")
    for kind in ("repl", "upstream-repl", "script", "cli", "trace", "slots", "constants", "bytes", "limits", "capture", "encoding"):
        rows = [r for k, r in records.items() if k.startswith(kind + "/")]
        print(kind, sum(r["match"] for r in rows), "/", len(rows))
    if failures:
        raise ValueError(("clox differential failed", failures))


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
