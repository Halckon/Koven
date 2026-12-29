"""Check the regex seen after jq's JSON string decoding, against native jq."""
import json
from pathlib import Path
import sys
import tempfile
from unicode_checks import run


def probes():
    # scan returns every hit, including embedded NULs and upper/lower edges.
    value = '0123456789@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}\0'
    value += ' u{5A} U{Z} \\u{5A} u005A U005A u005a Z uuu \\u005A \\U005A \\u \\Z λ'
    data = (json.dumps(value)+'\n').encode()
    for expr in (r'[A-\u005A]', r'[A-\U005A]', r'[\u-z]', r'[\U-Z]', r'[\u-\u]',
                 r'[^A-\u005A]', r'[\u005A-z]', r'[\x41-\u005A]', r'[\u-\x7a]',
                 r'\u', r'\U', r'\u005A', r'\U005A', r'\u{2}', r'\u\u', r'\u+',
                 r'\\u005A', r'\\\u005A', r'[\\u005A]', r'[A-\\u005A]',
                 r'\\U005A', r'[\\U005A]', r'[A-\\U005A]',r'\x5A',r'\x{5A}',
                 r'[\x{41}-\u]',r'[\x{41}-\U]',r'[\x{41}-\\u]',r'[\x{41}-\\U]',
                 r'\u{5A}',r'\U{Z}',r'\\\u{5A}',r'\u{1,2}'):
        yield ['-c','[scan('+json.dumps(expr)+')]'],data
    # A single jq escape is decoded by JSON before reaching Oniguruma.
    for filt in (r'[scan("\u005A")]',r'[scan("[A-\u005A]")]',r'[scan("\\u005A";"i")]',
                 r'[scan(" \\u 005A # more";"x")]',r'[scan("[A-\\u005A] # end";"x")]',
                 r'gsub("\\u005A";"@")',r'[splits("\\u005A")]'):
        yield ['-c',filt],data


def compare(reference, candidate):
    total=failed=0
    with tempfile.TemporaryDirectory() as work:
        for args, data in probes():
            expected=run(reference,args,data,work)
            if expected[0] or not expected[1] or expected[2]:
                raise ValueError((args,data,expected))
            actual=run(candidate,args,data,work)
            total+=1
            if actual!=expected:
                failed+=1
                print(args,expected,actual)
    print('jq escapes',total-failed,'/',total)
    return int(total!=40 or failed!=0)


if __name__=='__main__':
    sys.exit(compare(*(Path(arg).resolve() for arg in sys.argv[1:])))
