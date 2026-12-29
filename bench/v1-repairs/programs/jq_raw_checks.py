"""Compare jq raw string output, record framing and per-input failures."""
from pathlib import Path
import subprocess
import sys


def invoke(exe, flags, data):
    p = subprocess.run([exe, *flags], input=data, capture_output=True, timeout=4)
    return p.returncode, p.stdout, p.stderr


def cases():
    raw = '--raw-output0'
    # The two tests/shtest --raw-output0 witnesses. Stop at the offending
    # element, keep all prior terminators and discard later siblings.
    yield [raw, '.[]'], b'["a", "b"]', 0, 0
    yield [raw, '.[]'], br'["a", "c\u0000d", "b"]', 5, 1
    # A rejected result ends this input only. -e uses the last completed
    # input with output, unless the last input itself failed.
    yield [raw, '.'], b'"a"\n"b\\u0000"\n"c"\n', 0, 1
    yield [raw, '.[]'], br'["a","\u0000","x"] ["b","c"]', 0, 1
    yield [raw, '.'], b'"\\u0000"\n"\\u0000"\n', 5, 2
    yield [raw, '-e', '.'], br'"\u0000" false', 1, 1
    yield [raw, '-e', '.[]'], br'["x","\u0000"] []', 4, 1
    yield [raw, '-e', '.[]'], br'[true] ["x","\u0000"] []', 0, 1
    yield [raw, '-e', '.[]'], br'[false] ["x","\u0000"] []', 1, 1
    yield [raw, '-e', '.[]'], br'["x"] ["\u0000"]', 5, 1
    yield [raw, '-n', r'"\u0000"'], b'', 5, 1
    yield [raw, '-s', '.[]'], b'"ok"\n"\\u0000"\n', 5, 1
    yield [raw, '-R', '.'], b'one\nt\x00wo\nthree', 0, 1
    # Direct inputs are cancellable. Aggregating them with [inputs] first
    # consumes the whole stream, and a lexical definition hides the builtin.
    lines = b'"a"\n"\\u0000"\n"b"\n"c"\n'
    for expr in ('inputs', 'inputs | .', 'inputs | ., .', '[inputs][]'):
        yield [raw, '-n', expr], lines, 5, 1
    yield [raw, 'inputs'], lines, 0, 1
    yield [raw, '-n', 'inputs | .[]'], b'["a"]\n["\\u0000","bad"]\n["z"]\n', 5, 1
    yield [raw, '-n', 'def inputs: "ok"; inputs'], lines, 0, 0
    yield [raw, '-ne', 'inputs | select(. == "a")'], lines, 0, 0
    yield [raw, '-ne', 'inputs | select(. == "z")'], lines, 4, 0
    # A failed emission cancels later generators before they read the
    # next input. The outer driver still owns that input and its -e status.
    two = b'"\\u0000"\nfalse\n'
    for expr in ('., inputs', '.,input?', '(., inputs) | .', '., (inputs | .)',
                 'def read: ., inputs; read', 'def show(g): g; show(., inputs)',
                 'try (., inputs) catch "bad"', 'if . then .,input? else . end',
                 '. as $v | $v, inputs', '(. | .), input?'):
        yield [raw, '-je', expr], two, 1, 1
    # Only terminal raw strings are rejected. A consumer may transform
    # a NUL-bearing input into a valid string, array or numeric value.
    for expr in ('(inputs | .) | .', 'def read: inputs; read',
                 'def read(g): g; read(inputs)', 'inputs as $x | $x',
                 'inputs, .', 'inputs?', 'try inputs catch .', 'inputs | ., input?',
                 'inputs? | .', '(try inputs catch .) | .', 'def read: inputs; read | .',
                 'inputs | select(.) | .', '(inputs // .) | .', 'limit(3;inputs)',
                 'limit(2; inputs | .) | .', 'inputs | limit(1; ., input?)'):
        yield [raw, '-ne', expr], lines, 5, 1
    yield [raw, '-ne', 'inputs[]'], b'["ok"]\n["\\u0000"]\n["later"]\n', 5, 1
    yield [raw, '-ne', 'inputs.x'], b'{"x":"\\u0000"}\n{"x":1}\n', 5, 1
    yield [raw, '-ne', 'inputs | length'], lines, 0, 0
    yield [raw, '-ne', '[inputs]'], lines, 0, 0
    yield [raw, '-ne', 'inputs | [. ]'], lines, 0, 0
    yield [raw, '-ne', 'def inputs: false; inputs, inputs'], lines, 1, 0
    yield [raw, '-ne', 'try error("oops") catch .'], lines, 0, 0
    yield [raw, '-ne', 'limit(1; inputs), input'], b'"a"\n"b"\n', 0, 0
    yield [raw, '-ne', 'limit(0; inputs), input'], b'"a"\n"b"\n', 0, 0
    yield [raw, '-ne', 'inputs // "fallback"'], b'null\nfalse\n', 0, 0
    yield [raw, '-ne', 'inputs // "fallback"'], b'null\n1\nfalse\n2\n', 0, 0
    yield [raw, '-ne', 'try (. | error("inner")) catch "caught"'], b'', 0, 0
    yield [raw, '-ne', '(try error("oops") catch .) | .'], b'', 0, 0
    # Scalar leaves still honor a bounded consumer's demand.
    yield [raw, '-ne', 'limit(1;while(.==null;error("bad")))'], b'', 1, 0
    for generator in ('repeat(input)', 'repeat(inputs)', 'inputs'):
        yield [raw, '-ne', f'limit(1;{generator}), input'], b'"a"\n"b"\n', 0, 0
    yield [raw, '-ne', 'limit(3; repeat(input))'], lines, 5, 1
    yield [raw, '-ne', 'limit(1; limit(2; inputs)), input'], b'"a"\n"b"\n', 0, 0
    yield [raw, '-ne', 'try (inputs | error("inner")) catch "caught"'], lines, 0, 0
    for expr in ('inputs + ""', '"" + inputs', '(inputs + "") | .',
                 'foreach inputs as $x (.; $x)', 'foreach inputs as $x (0; .+1; $x)'):
        yield [raw, '-ne', expr], lines, 5, 1
    yield [raw, '-ne', 'foreach inputs as $x (0; .+$x)'], b'1\n2\n3\n', 0, 0
    yield [raw, '-ne', 'inputs + inputs'], b'1\n2\n3\n', 0, 0
    yield [raw, '-ne', '(1,2) + (10,20)'], b'', 0, 0
    yield [raw, '-ne', 'inputs + 1'], b'1\n2\n3\n', 0, 0
    # A bounded consumer must not surface an error beyond its last value.
    pair = b'[1,2]\n'
    for expr in ('limit(1; (true,error("oops")) or false)',
                 'limit(1; label $x | (1, error("oops")))',
                 'limit(2; label $x | (1,2,error("oops")))',
                 'limit(1; .[0,error("oops")])'):
        yield [raw, '-e', expr], pair, 0, 0
    yield [raw, '-e', 'limit(1; (false,error("oops")) and true)'], pair, 1, 0
    # A failure before the bound is still observable, after all values
    # emitted so far. A pipe may itself stop before that failure.
    for expr in ('try limit(3; label $x | (1,2,error("oops"))) catch .',
                 'try (label $x | (1,2,error("oops"))) catch .',
                 'try (limit(3; label $x | (1,2,error("oops"))) | .+1) catch .',
                 'limit(1; ((true,error("oops")) or false) | .)'):
        yield [raw, '-e', expr], pair, 0, 0
    # A failed aggregate has no result, even when its evaluator retained
    # a provisional value. Neither a pipe nor limit may observe that value.
    for agg in (r'last("\u0000",error("oops"))', 'last(1,error("oops"))',
                'reduce (1,error("oops")) as $x (0; .+$x)',
                'isempty(error("oops"))', 'any(error("oops"); .)', 'all(error("oops"); .)',
                'any((false,error("oops"));.)', 'all((true,error("oops"));.)',
                'IN(1;2,error("oops"))'):
        for form in (agg, f'({agg} | .)', f'limit(1; {agg})',
                     f'limit(1; {agg} | .)', f'(limit(1; {agg}) | .)'):
            yield [raw, '-ne', f'try {form} catch .'], b'', 0, 0
    yield [raw, '-ne', 'try (last(1,error("oops")) | input) catch .'], b'false\n', 0, 0
    yield [raw, '-ne', '(try (last(1,error("oops")) | input) catch .), input'], b'false\n', 1, 0
    # Labels and Boolean operators pass through already emitted results.
    for expr in ('try (label $x | (1,error("oops")) | .) catch .',
                 'try limit(1; label $x | last(1,error("oops"))) catch .',
                 'try limit(1; last(1,error("oops")) or false) catch .',
                 'try limit(1; (false,error("oops")) or true) catch .',
                 'try limit(1; (true,error("oops")) and true) catch .',
                 'try (label $x | (1,break $x,2)) catch .',
                 'last(1,2)', 'reduce (1,2) as $x (0; .+$x)',
                 'try limit(1; (false,error("oops")) or (true,error("oops"))) catch .'):
        yield [raw, '-ne', expr], b'', 0, 0
    # first has the same one-value boundary as limit(1; ...). A select
    # predicate can emit valid results before its later error.
    for expr in ('try first(last(1,error("oops"))) catch .',
                 'try first(reduce (1,error("oops")) as $x (0; .+$x)) catch .',
                 'try (select(true,error("oops")) | .) catch .',
                 'try (select(last(1,error("oops"))) | .) catch .',
                 'try (first(select(true,error("oops"))) | "ok") catch .',
                 'try (select(true,true,error("oops")) | "ok") catch .'):
        yield [raw, '-ne', expr], b'', 0, 0
    # Ordinary filters can deliver valid values before an error. Keep
    # that prefix through pipes and allow limit to stop at its first value.
    for expr in ('("abc",1)[0:1]', '-(1,error("oops"))',
                 '"abc"|startswith(("a",error("oops")))',
                 '{"a":"b"}|getpath((["a"],error("oops")))',
                 '"abc"|split(("b",error("oops")))',
                 '"abc"|test(("b",error("oops")))',
                 '"abc"|contains(("b",error("oops")))'):
        for form in (f'({expr})', f'limit(1; ({expr}))', f'(({expr}) | .)',
                     f'limit(1; ({expr}) | .)'):
            yield [raw, '-ne', f'try {form} catch .'], b'', 0, 0
    # A later error cannot hide an earlier NUL rejection.
    for expr in (r'("\u0000",1)[0:1]', r'{"a":"\u0000"}|getpath((["a"],error("oops")))'):
        for form in (f'({expr})', f'limit(1; ({expr}))', f'(({expr}) | .)'):
            yield [raw, '-ne', f'try {form} catch .'], b'', 5, 1
    # A failed collection traversal must not emit a partial collection,
    # null accumulator or sorted result, even when limit requests one value.
    for agg in ('map(.)', 'map_values(.)', 'add', 'sort', 'sort_by(.)', 'group_by(.)',
                'unique', 'unique_by(.)', 'min', 'max', 'min_by(.)', 'max_by(.)',
                'keys', 'keys_unsorted', 'to_entries', 'with_entries(.)'):
        for form in (f'({agg} | .)', f'limit(1; {agg})'):
            yield [raw, '-ne', f'try {form} catch "caught"'], b'', 0, 0
    # A key is the right-hand generator. Stop it as soon as a lookup
    # rejects the output, leaving subsequent records to the outer driver.
    yield [raw, '-e', 'if type == "array" then .[inputs] else . end'], b'["\\u0000"]\n0\nfalse\n', 1, 1
    yield [raw, '-e', 'if type == "object" then .[inputs] else . end'], b'{"a":"\\u0000"}\n"a"\ntrue\n', 0, 1
    yield [raw, '-e', '.[0]'], pair, 0, 0
    yield [raw, '-e', '.[-1]'], pair, 0, 0
    yield [raw, '-e', '.[9]'], pair, 1, 0
    yield [raw, '-e', '.x'], b'{"x":"ok"}\n', 0, 0
    for expr in ('([1,2],[3,4])[0,1]', '([1,2],[3,4])[1,0]',
                 '([1,2],[3,4])[.[] | .-1]', '.[0:1]', '(10,20) - (1,2)',
                 '.[1,0] + .[0,1]'):
        yield [raw, '-e', expr], pair, 0, 0
    # ASCII output serializes strings with quotes even under raw flags.
    # A JSON sequence prefix applies only to non-raw outputs.
    mixed = '["é𐀀","a\\u0000b",null,false,42,{"x":"y"}]'.encode()
    for flags in (['-ar'], ['-aj'], [raw, '-a'], [raw, '-Ca'],
                  ['-r'], ['-j'], ['-a'], ['-c']):
        yield [*flags, '.[]'], mixed, 0, 0
    for flags in ([raw, '-j'], ['-j', raw], [raw], ['-jr']):
        yield [*flags, '.[]'], b'["a","",3,false]', 0, 0
    for flags in (['-r'], ['-j'], ['-ar'], [raw], [raw, '-a'], ['-c']):
        yield ['--seq', *flags, '.'], b'\x1e"abc"\n\x1e123\n\x1e""\n', 0, 0


if __name__ == '__main__':
    candidate, reference = map(Path, sys.argv[1:])
    passed = total = 0
    for flags, data, status, errors in cases():
        ref = invoke(reference.resolve(), flags, data)
        if (ref[0] != status or ref[2].count(b'Cannot dump a string containing NUL') != errors
                or ref[2].count(b'\n') != errors):
            raise ValueError(('unexpected reference', flags, data, ref))
        got = invoke(candidate.resolve(), flags, data)
        total += 1
        if got == ref:
            passed += 1
        else:
            print(total, flags, data, ref, got)
    print('jq raw records', passed, '/', total)
    sys.exit(int(passed != total or total != 244))
