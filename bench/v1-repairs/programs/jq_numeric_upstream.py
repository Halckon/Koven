"""Re-use jq's ordering, literal, binary64 and abs tests, keeping the raw streams too."""
import json
from pathlib import Path
import sys
import tempfile

from corpora import digest, execute, jq_cases, jq_golden


def replay(root, ref, app, out):
    if digest((root/'tests/jq.test').read_bytes()) != '35aade216e95e78e63e77011fb4588856a5d04d6ac7be572ad382a3430d8b4d5':
        raise ValueError('unexpected jq.test digest')
    wanted = [f'jq/{n}' for n in (1396, 1400, 1408, 1412, 1416, 1420, 1833, 1839, 1843, 1847, 1854, 1858, 1862, 1866, 1871, 1880, 1884, 1888, 1893)]
    rows = {}
    for key, program, args, data, expected in jq_cases(root):
        if key not in wanted:
            continue
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            original = execute([ref, *args], a, data)
            candidate = execute([app, *args], b, data)
        if not jq_golden(original, expected):
            raise ValueError((key, original))
        rows[key] = dict(input=digest(program+b'\n'+data), exact=original == candidate,
                         golden=jq_golden(candidate, expected), codes=[original[0], candidate[0]],
                         stdout=[digest(r[1]) for r in (original, candidate)],
                         stderr=[digest(r[2]) for r in (original, candidate)])
        if not rows[key]['exact']:
            print(key, original, candidate)
    if list(rows) != wanted:
        raise ValueError(list(rows))
    out.write_text(json.dumps(rows, indent=2)+'\n')
    print('upstream ordering and decimal', sum(r['exact'] for r in rows.values()), '/', len(rows))
    return int(not all(r['exact'] and r['golden'] for r in rows.values()))


if __name__ == '__main__':
    sys.exit(replay(*(Path(p).resolve() for p in sys.argv[1:])))
