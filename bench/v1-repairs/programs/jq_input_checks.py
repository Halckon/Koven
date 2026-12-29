"""Compare jq 1.7.1 membership results, cancellation and unread input."""
from pathlib import Path
import sys

from jq_raw_checks import invoke


def membership():
    # A match cancels both producers. Errors before a match must still fire.
    for expr, expected in (
        ('1 | IN(1,error("late"))', 'true'),
        ('1 | IN(0,1,error("late"))', 'true'),
        ('IN(1;1,error("late"))', 'true'),
        ('IN((1,error("late"));1)', 'true'),
        ('IN((0,1,error("late"));1,error("later"))', 'true'),
        ('IN(error("unused");empty)', 'false'),
        ('null | IN(null,false)', 'true'),
        ('false | IN(null,0,empty)', 'false'),
        ('{"a":[0]} | IN({"a":[0]},error("late"))', 'true'),
        ('"\\u0000" | IN("\\u0000",error("late"))', 'true'),
        ('def IN(f): 42; IN(error("unused"))', '42'),
        ('def IN(a;b): 24; IN(1;error("unused"))', '24'),
        ('def probe(g): 1 | IN(g); probe(1,error("late"))', 'true'),
        ('try IN((error("left"));error("right")) catch .', '"right"'),
        ('try IN((0,error("left"));1) catch .', '"left"'),
        ('try IN(0;1,error("right")) catch .', '"right"'),
        ('try (IN(1;1,error("unused")) | error("outer")) catch .', '"outer"'),
        ('IN(1;limit(1;2,1))', 'false'),
        ('IN(1;limit(2;2,1,error("late")))', 'true'),
        ('IN(1;first(0,1))', 'false'),
        ('IN(true; IN(1;1,error("late")))', 'true'),
        ('[IN(1;1,error("late")),IN(empty;empty)]', '[true,false]'),
        ('try IN(0;empty,error("late")) catch .', '"late"'),
    ):
        yield expr, b'', expected, 0
    for expr in ('IN(1;0,error("early"))', 'IN(empty;error("early"))',
                 'IN(error("early");1)', '1 | IN(error("early"),1)'):
        yield expr, b'', '', 5
    # Reading the suffix exposes over-consumption even if the boolean agrees.
    data = b'1\n2\n3\n4\n5\n'
    for expr, expected in (
        ('1 | IN(inputs)', 'true\n[2,3,4,5]'),
        ('3 | IN(inputs)', 'true\n[4,5]'),
        ('0 | IN(inputs)', 'false\n[]'),
        ('1 | IN(1,input)', 'true\n[1,2,3,4,5]'),
        ('IN(input;empty)', 'false\n[1,2,3,4,5]'),
        ('IN(input;0,2)', 'true\n[3,4,5]'),
        ('IN((input,input);3,4)', 'true\n[5]'),
        ('IN((input,input);1,2)', 'true\n[2,3,4,5]'),
        ('IN((input?,input?);(input,input))', 'false\n[]'),
        ('IN(2;inputs | select(. > 1))', 'true\n[3,4,5]'),
        ('IN(2;inputs | . + 1)', 'true\n[2,3,4,5]'),
        ('IN(2;limit(3;inputs))', 'true\n[3,4,5]'),
        ('IN(3;limit(2;inputs))', 'false\n[3,4,5]'),
        ('IN(2;[inputs][])', 'true\n[]'),
        ('IN(input?;inputs)', 'false\n[]'),
        ('IN(inputs;3)', 'true\n[4,5]'),
        ('def inputs: 2; IN(2;inputs)', 'true\n[1,2,3,4,5]'),
        ('def read(g): g; IN(2;read(inputs))', 'true\n[3,4,5]'),
        ('IN(2;inputs as $x | $x)', 'true\n[3,4,5]'),
        ('IN(2;try inputs catch 0)', 'true\n[3,4,5]'),
    ):
        yield '(' + expr + '), [inputs]', data, expected, 0


def parameters():
    # Keep the original dot for the function body. A captured filter
    # evaluates at its invocation site, while a value argument is bound.
    for expr, expected in (
        ('def f($x): $x; IN(1;f(inputs))', 'true\n[2,3,4]'),
        ('def f($x): $x; IN(3;f(inputs))', 'true\n[4]'),
        ('def f($x): $x; IN(f(inputs);2)', 'true\n[3,4]'),
        ('def f($x): $x; IN(1;f(1,input))', 'true\n[1,2,3,4]'),
        ('def f($x): $x; IN(1;f(1,error("late")))', 'true\n[1,2,3,4]'),
        ('def f($x): $x; IN(1;f(empty))', 'false\n[1,2,3,4]'),
        ('def f($x): .+$x; 10 | IN(12;f(inputs))', 'true\n[3,4]'),
        ('def f($x): $x,$x+10; IN(11;f(inputs))', 'true\n[2,3,4]'),
        ('def f($x): $x; 10 as $x | IN(11;f(inputs+$x))', 'true\n[2,3,4]'),
        ('def f($x): $x; def g(a): f(a); IN(2;g(inputs))', 'true\n[3,4]'),
        ('def f($x): $x; IN(2;f(f(inputs)))', 'true\n[3,4]'),
        ('def f($x): $x; IN(1;f(limit(2;inputs)))', 'true\n[2,3,4]'),
        ('def f($x): $x; IN(3;f(limit(2;inputs)))', 'false\n[3,4]'),
        ('def f($x): $x; IN(3;limit(2;f(inputs)))', 'false\n[3,4]'),
        ('def f($x): $x; IN(3;f([inputs][]))', 'true\n[]'),
        ('def select($x): $x; IN(2;select(inputs))', 'true\n[3,4]'),
        ('def inputs: 1,2; def f($x): $x; IN(2;f(inputs))', 'true\n[1,2,3,4]'),
        ('def f(a): a; IN(2;f(inputs))', 'true\n[3,4]'),
        ('def f($x): [$x,$x]; IN([1,1];f(inputs))', 'true\n[2,3,4]'),
        ('def f($x): $x; try IN(1;f(error("early"),1)) catch .', '"early"\n[1,2,3,4]'),
        ('def f($x): error("body"); try IN(1;f(try 1 catch 0)) catch .', '"body"\n[1,2,3,4]'),
        ('def f($x): $x; IN(2;f(try error("fail") catch 2))', 'true\n[1,2,3,4]'),
    ):
        yield '(' + expr + '), [inputs]', b'1\n2\n3\n4\n', expected, 0
    # Direct --raw-output0 emission shares the same producer. It must
    # stop at a rejected NUL output and leave the next input untouched.
    for status, expr in (
        (4, 'def f($x): $x; f(inputs)'),
        (4, 'def f($x): $x; f(inputs | .)'),
        (4, 'def f($x): $x; f(inputs) | .'),
        (1, 'def f($x): $x; f((.,inputs))'),
        (1, 'def f($x): $x; f(.,if . == "\\u0000" then error("late") else empty end)'),
        (0, 'def f($x): $x; first(f(inputs)), [inputs]'),
    ):
        yield expr, b'"a"\n"\\u0000"\nfalse\n', None, status


def counts():
    for body in ('input', 'inputs'):
        for count, data in (('(input,input)', '1 1 3 3'), ('(input,input)', '1 3 4 5'),
                            ('(input,input)', '0 1 3 5'), ('(1,error("late"))', '3 4'),
                            ('(input,1)', '1 2 3 4'), ('(1,1)', '4 3 2')):
            yield f'IN(3;limit({count};{body})), [inputs]', data
    yield 'IN(3;limit((input,input);limit(1;inputs))), [inputs]', '1 1 3 3'
    yield 'IN(limit((input,input);input);3), [inputs]', '1 1 3 3'
    yield 'IN(3;first(limit((input,input);inputs))), [inputs]', '1 3 4 5'
    yield 'IN(3;limit((0,1);inputs)), [inputs]', '3 4'
    yield 'IN(3;limit(empty;inputs)), [inputs]', '3 4'

    # A try in the count must never catch an error from the stream it limits.
    yield '(try IN(2;limit((try 1 catch 1);input | if .==1 then error("body") else . end)) catch .), [inputs]', '1 2 3 4 5'
    yield '(try IN(2;limit((try error("count") catch 1);input)) catch .), [inputs]', '2 3 4'
    yield '(try IN(2;limit(1;(try error("body") catch input))) catch .), [inputs]', '2 3 4'


def limits():
    for expr, data in counts():
        yield expr, (data.replace(' ', '\n')+'\n').encode(), None, 0


def scopes():
    # A try in the producer cannot catch errors from the consumer, even
    # if a nested pipe added more receivers before the error was raised.
    for body in ('error("boom")', '. | error("boom")'):
        limit = f'limit((try 1);{body})'
        for expr in (limit, f'IN(2;{limit})', f'IN(({body});try 1)',
                     f'def f($x): {body}; IN(1;f(try 1))'):
            yield expr, b'', '', 5
    yield ('def f($x): input | if .==1 then error("body") else . end; '
           '(try IN(2; f(try 1 catch 1)) catch .), [inputs]'), b'1\n2\n3\n', '"body"\n[2,3]', 0


def generators():
    # Both arguments of IN can be infinite. Each must stop before the
    # next input or error. The final array exposes the unread suffix.
    for expr in (
        'IN(1;repeat(input))', 'IN(repeat(input);1)', 'IN(2;repeat(input))',
        'IN(1;repeat(input,error("late")))', 'IN(2;repeat(input) | select(.>1))',
        'IN(0;range(inputs))', 'IN(range(inputs);0)', 'IN(1;range(inputs))',
        'IN(1;range(input;inputs))', 'IN(0;range(0;inputs))',
        'IN(1;range(inputs;input))', 'IN(1;range(input;input;inputs))',
        'IN(0;range(0;input;inputs))', 'IN(3;range(3;0;-1))',
        'IN(0;range(1,error("late")))', 'IN(1;range(1;2,error("late")))',
        'limit((input,input);input)', 'limit((input,input);inputs)',
        'limit(2;range(inputs))', 'first(range(inputs))',
        'def range(x): 2; IN(2;range(input))', 'def repeat(x): 2; IN(2;repeat(input))',
    ):
        yield '(' + expr + '), [inputs]', b'1\n2\n3\n4\n', None, 0


def ordinary():
    # The function body and its argument share stdin, also in JSON mode.
    for expr in (
        'def first(g): g | input; first(inputs)',
        'def limit(k;g): g | input; limit(2;inputs)',
        'def f($x): input; f(inputs)',
        'def f($x): [$x,input]; f(inputs)',
        'def f($x): [$x,input]; f(input,input)',
        'def f($x): .+$x; 10 | f(inputs)',
        'def f($x): $x; f(empty)',
        'def f($x): $x; f(1,2)',
        'def f($x): $x; f("\\u0000") | length',
        'def f($x): input; def g(h): f(h); g(inputs)',
        'def f($x): if $x == 1 then input else $x end; f(inputs)',
        'def f($x): . | error("body"); try f(try 1) catch .',
    ):
        yield '(' + expr + '), [inputs]', b'1\n2\n3\n4\n', None, 0


def check(candidate, reference, group, size):
    total = failures = 0
    for expr, data, expected, status in group():
        # Raw NUL rejection is specific to --raw-output0 with ordinary input.
        nul = group == parameters and expected is None
        for raw in ((True,) if nul else (False, True)):
            args = (['--raw-output0'] if raw else []) + (['-ce'] if nul else ['-nc']) + [expr]
            want = invoke(reference, args, data)
            if (want[0] != status or (nul and b"Cannot dump" not in want[2]) or
                    (not raw and expected is not None and
                    want[1] != ((expected+'\n').encode() if expected else b''))):
                raise ValueError(('unexpected reference', args, data, want))
            got = invoke(candidate, args, data)
            total += 1
            if got != want:
                failures += 1
                print(total, args, data, want, got)
    if total != size:
        raise ValueError((group.__name__, total, size))
    print('jq', group.__name__, total-failures, '/', total)
    return failures


if __name__ == '__main__':
    candidate, reference = (Path(arg).resolve() for arg in sys.argv[1:])
    groups = ((membership, 94), (parameters, 50), (limits, 40), (scopes, 18), (generators, 44), (ordinary, 24))
    sys.exit(int(bool(sum(check(candidate, reference, group, size) for group, size in groups))))
