"""Check the key aliases and value presence rules of jq's from_entries."""
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from corpora import digest, execute, jq_cases, jq_golden


def cases(root):
    for path, expected in (
        ('tests/jq.test', '35aade216e95e78e63e77011fb4588856a5d04d6ac7be572ad382a3430d8b4d5'),
        ('tests/man.test', '1d0c31386e6d431807ba1e0a2127c8e30705732355eafe8b794a70d1619d4f88'),
        ('src/builtin.jq', '992a8131544edfd9cfcfe48a5604b2f3b6bcac193db7c72d0c66311e92e1149e'),
    ):
        if digest((root / path).read_bytes()) != expected:
            raise ValueError(path)
    wanted = [f'jq/{i}' for i in (177, 619, 1436, 1440, 1444, 1665, 1685, 1689, 1697, 1701, 1705, 1709, 1713, 2019)]
    wanted.extend(('man/296', 'man/300', 'man/304'))
    selected = {k: (args, data, golden) for k, _, args, data, golden in jq_cases(root) if k in wanted}
    for key in wanted:
        yield key, *selected[key], 0
    # jq.test:1440 uses one spelling per entry. Combine those spellings
    # to distinguish key // Key // name // Name from has("value").
    args, data, _ = selected['jq/1440']
    entries = json.loads(data)
    for i, field in enumerate(('key', 'Key', 'name')):
        for value in (False, None):
            entry = {**entries[i+1], field: value}
            yield f'alias/{i}/{value}', args, encode([entry]), None, 0
    for key, value in (
        ('precedence', [{'key': '', 'Key': 'x', 'value': False, 'Value': 99},
                        {'name': 'x', 'Name': 'y', 'value': None, 'Value': 42}]),
        ('duplicate', [*entries, {'key': False, 'Name': 'a', 'Value': 9}]),
        ('object', {'x': {'Key': None, 'name': 'a'}}),
        ('empty', []),
    ):
        yield key, args, encode(value), None, 0
    for i, value in enumerate((None, False, 2, 'test', [None], [2], [[]], [{}],
                               [{'key': False}], [{'Name': False}], [{'key': 0, 'Key': 'b'}],
                               [*entries, {'key': True}], [{'key': [1]}], [{'key': {'a': 1}}])):
        yield f'invalid/{i}', args, encode(value), None, 5
    yield 'with/alias', ['-c', '--', 'with_entries({key:false,Name:.key,Value:.value})'], encode({'a': 1}), None, 0
    yield 'with/invalid', ['-c', '--', 'with_entries(.)'], encode([1]), None, 5
    yield 'catch', ['-c', '--', 'try from_entries catch .'], encode([{'key': 1}]), None, 0

    # Input strings have one leading quote. For invalid keys use an array
    # containing a string, with two leading bytes before the text.
    for i, value in enumerate(('x'*12, 'x'*13, '雪'*4, '雪'*4+'a', 'ab\n'*6, 123456789012345,
                               [{'key': 12345678901234}], [{'key': 123456789012345}],
                               [{'key': {'雪雪雪雪': 1}}], [{'key': ['a'*10]}], [{'key': ['a'*11]}])):
        yield f'width/{i}', args, encode(value), None, 5
    for char in ('é', '雪', '🌲'):
        for kept in range(len(char.encode())+1):
            # Cut before the character, cut at each continuation, or keep the complete scalar.
            suffix = char + 'abcd'
            yield f'input/{char}/{kept}', args, encode('a'*(10-kept)+suffix), None, 5
            key = ['a'*(9-kept)+suffix]
            yield f'key/{char}/{kept}', args, encode([{'key': key}]), None, 5
    for label, program, value in (
        ('catch', 'try from_entries catch .', [{'key': ['雪🌲🌲🌲']}]),
        ('iterate', 'try .[] catch .', 'aa🌲🌲🌲🌲'),
        ('insert', 'try {(.):1} catch .', {'abc': '🌲🌲🌲🌲'}),
        ('builtin', 'try -. catch .', '雪🌲🌲🌲'),
        ('pair', 'try (. + .[0]) catch .', ['雪🌲🌲🌲']),
    ):
        yield f'width/{label}', ['-c', '--', program], encode(value), None, 0


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':')).encode()+b'\n'


def check(root, ref, app, out):
    rows = {}
    for key, args, data, golden, status in cases(root):
        with TemporaryDirectory() as a, TemporaryDirectory() as b:
            original = execute([ref, *args], a, data)
            candidate = execute([app, *args], b, data)
        if key in rows or original[0] != status or (golden is not None and not jq_golden(original, golden)):
            raise ValueError((key, original))
        rows[key] = dict(input=digest(args[-1].encode()+b'\n'+data), exact=original == candidate,
                         codes=[original[0], candidate[0]], stdout=[digest(r[1]) for r in (original, candidate)],
                         stderr=[digest(r[2]) for r in (original, candidate)])
        if original != candidate:
            print(key, original, candidate)
    # The jq and man suites repeat two to_entries/with_entries inputs.
    if len(rows) != 84 or len({row['input'] for row in rows.values()}) != 82:
        raise ValueError(list(rows))
    out.write_text(json.dumps(rows, indent=2)+'\n')
    print('entries', sum(r['exact'] for r in rows.values()), '/', len(rows))
    return int(not all(r['exact'] for r in rows.values()))


if __name__ == '__main__':
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
