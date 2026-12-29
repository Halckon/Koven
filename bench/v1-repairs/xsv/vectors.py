"""Inputs for the pinned xsv join command, including malformed bytes and files."""

import itertools

def keys():
    left = 'city,state\r\n Boston ,MA\r\nBOSTON,MA\r\n\t,NY\r\n,CA\r\nMiami,FL\r\n'.encode()
    right = 'city,place\nboston,Garden\nBoston,Logan\n,unknown\nAlbany,NY\n'.encode()
    for mode in ([], ['--left'], ['--right'], ['--full'], ['--cross']):
        for fold in ([], ['--no-case']):
            for nulls in ([], ['--nulls']):
                yield [*mode, *fold, *nulls], 'city', left, 'city', right, 0

    # Trim Unicode White_Space only. Lowercase is scalar-by-scalar, using
    # the first scalar for dotted I. It is neither case folding nor final sigma.
    a = '\u3000É\u00a0,1\nİ,2\nΟΣ,3\n\x1cA,4\nẞ,5\nK,6\n"\nX\t",7\n'.encode()
    b = 'é,a\ni,b\ni\u0307,c\nοσ,d\nος,e\na,f\nß,g\nss,h\nk,i\nx,j\n'.encode()
    yield ['--no-case', '-n', '--full'], '1', a, '1', b, 0
    yield ['-n', '--full'], '1', a, '1', b, 0
    yield ['--full', '-n', '--nulls'], '1', b'""\nA\n', '1', b'""\nB\n', 0
    yield ['--right'], '1', b'k\n1\n', '1', b'v\n1\n2\n', 0
    # Concatenating columns or skipping an empty part would spuriously match.
    yield ['-n', '--no-case', '-d;'], '1,2', b'a;bc\nab;c\n ;X\n', '2,1', b'c;AB\nX;\n', 0
    yield ['-n', '--nulls'], '1,2', b' ,A\n', '2,1', b'A,\n', 0
    yield ['-n'], '!1', b'1\n2\n', '!1', b'a\nb\n', 0

    # Empty inputs contribute no columns, including in the output header.
    yield [], '', b'', '', b'', 0
    for mode in (['--full'], ['--right'], ['--left'], ['--cross']):
        yield mode, '', b'', '!1', b'h\n1\n""\n', 0
        yield mode, '!1', b'h\n1\n""\n', '', b'', 0

    # A malformed field stays byte-identical, even in --no-case. Valid
    # fields of the same record still trim and lowercase. Neither genuine
    # marker-range scalars nor replacement characters can alias raw bytes.
    marker = '\U0010feff'
    key = marker.encode()
    clean = key + b',v\n' + key + b',1\nA,2\n\xef\xbf\xbd,3\n'
    raw = (key + b',v\n\xff,b\n\x80,c\n' + key + b',d\n a ,\x80\n'
           b'\xffA ,e\n\xffa,f\n"X\nY",g\n"q,""z",h\n\x00,i\n')
    for x, y in ((clean, raw), (raw, clean), (raw, raw)):
        for mode in ([], ['--no-case', '--full'], ['--right'], ['--cross']):
            yield mode, marker, x, marker, y, 0
    yield ['-n', '--no-case'], '1,2', b'\xffA , X\n', '1,2', b'\xffa,x\n\xffA ,x\n\xffA,x\n', 0
    for mode in ([], ['--right'], ['--cross']):
        yield mode, '1,2', left, '1', right, 1
    for pair in itertools.combinations(('--left', '--right', '--full', '--cross'), 2):
        yield list(pair), 'city', left, 'city', right, 1
    yield [], '1', None, '1', right, 1
    yield [], '1', left, '1', None, 1


def selectors():
    a = b'id,1,id,,v\n1,2,3,4,A\n2,3,4,5,B\n'
    b = b'id,k\n2,a\n3,b\n4,c\n5,d\n'
    for bad in ('"oops', 'id[1', 'id[abc]', '"id"junk'):
        yield [], 'missing', a, bad, b, 1
        yield [], '1,missing,' + bad, a, '1', b, 1
        yield ['--full', '--left'], '2', b'', bad, b, 1
    for selector in ('"1"', '1[0]', '"1"[0]', 'id[1]', 'id[+1]', 'id[01]', '1,',
                     '""', '[0]', '+1', '001', '5-5', '!1-4', '"id"[1]'):
        yield [], selector, a, '1', b, 0
    for selector in ('id[2]', 'v[1]', 'not-here', '0', '6', '"6"', '2147483648', '18446744073709551615',
                     '18446744073709551616', 'id[18446744073709551616]', 'id[18446744073709551615]',
                     'id[]', 'id[-1]', 'id[x]', '"id', 'id[1', 'id[1]x', '"id"x', 'a-b-',
                     '\U0010feff', '"q""y"', 'id""'):
        yield [], selector, a, '1', b, 1
    for selector in (',1', '1,,', '3-2', '-2', '4-', 'id[1]-1[0]', '1,1'):
        yield [], selector, a, '1,1', b, 0
    yield [], '1', a, '2,', b, 0
    yield [], '1', a, '3', b, 1
    yield [], '1', b'', '1', b, 1
    yield [], '1', a, '1', b'', 1
    yield [], '-', b'', '1', b, 0
    yield [], '1', a, '-', b'', 0
    yield [], '"q""y"', b'"q""""y"\n2\n', '1', b, 0
    yield [], '"x,y-z[0]"', b'"x,y-z[0]"\n2\n', '1', b, 0
    marker = '\U0010feff'
    yield [], marker, marker.encode() + b',\xff\n2,a\n', '1', b, 0
    yield ['-n'], marker, a, '1', b, 1
    yield ['-n'], '"1"', a, '1', b, 0
    yield ['-n'], '1[0]', a, '1', b, 1
    yield ['-n'], 'id', a, '1', b, 1
    yield [], '!', a, '!', b, 0
    yield ['-n'], '!', a, '!', b, 0
    yield [], '!', b'id\n1\n', '1', b, 1
    yield ['--left', '--full'], '!', b'id\n1\n', '1', b, 1
    yield ['--left', '--full'], '1', b'', '1', b, 1


SENTINEL = b'keep this output\x00\xff\n'


def invalid():
    for name, options in (
        ('typo', ['--no-caes']), ('short', ['-i']), ('stacked', ['-ni']),
        ('order', ['--right', '--right']), ('repeat', ['--nulls', '--nulls']),
        ('alias', ['-n', '--no-headers']), ('cluster', ['-nn']),
        ('output', ['--output=other.tsv']), ('delimiter', ['-d,', '--delimiter=;']),
        ('value', ['--full=1']), ('boolean', ['--no-case=']),
        ('unrelated', ['--ignore-case']), ('other', ['--bogus']),
        ('typo-left', ['--lft']), ('typo-delimiter', ['--delimter']),
        ('unicode', ['-é']), ('unknown-value', ['--no-cas=1']),
        ('unknown-first', ['--full', '--full', '--bad']),
        ('bad-delimiter', ['--delimiter=π']), ('empty-delimiter', ['--delimiter=']),
        ('missing-value', ['-d']), ('missing-output', ['--output']),
        ('extra', ['extra']), ('duplicate-help', ['-h', '--help']),
    ):
        yield name, ['1', 'a.csv', '1', 'b.csv', '-o', 'out.tsv', *options]
    yield 'compact-space', ['1', 'a.csv', '1', 'b.csv', '-oout name.tsv']
    yield 'compact-tab', ['1', 'a.csv', '1', 'b.csv', '-d\t', '-o', 'out.tsv']
    yield 'before-read', ['--rigth', '1', 'missing.csv', '1', 'b.csv', '-o', 'out.tsv']
    yield 'too-few', ['1', 'a.csv', '-o', 'out.tsv']
    yield 'before-conflict', ['--cross', '--full', '--bad', '1', 'a.csv', '1', 'b.csv', '-o', 'out.tsv']


def options():
    data = {'a.csv': b'key,value\n1,x\n', 'b.csv': b'key,tag\n1,y\n'}
    for name, args in invalid():
        for existing in (False, True):
            targets = ['out.tsv', 'other.tsv', 'out name.tsv']
            initial = {path: SENTINEL for path in targets} if existing else {}
            yield 'invalid/' + name + ('/existing' if existing else '/new'), args, data, initial
    for flag in ('-h', '--help'):
        yield 'help/' + flag, [flag, '1', 'a.csv', '1', 'b.csv', '-o', 'out.tsv'], data, {'out.tsv': SENTINEL}

    # Force quoting to change between output formats. Neither the first
    # input's extension nor an explicit input delimiter controls the writer.
    csv = b'key,value\n1,"a,b"\n2,"tab\tvalue"\n3,"a\n""b"\n'
    tsv = b'key\ttag\n1\ta,b\n2\t"tab\tvalue"\n4\t\xff\n'
    custom = b'key;attr\n1;x,y\n2;y\tz\n'
    for name, left, a, right, b, flags in (
        ('left', 'a.tsv', tsv, 'b.csv', csv, ['--full']),
        ('right', 'a.csv', csv, '表.tsv', tsv, ['--right']),
        ('both', 'a.tsv', tsv, 'b.tsv', tsv, ['--left']),
        ('neither', 'a.csv', csv, 'b.csv', csv, ['--cross']),
        ('hidden', '.tsv', csv, 'b.TSV', csv, []),
        ('override', 'a.tsv', custom, 'b.csv', custom, ['--delimiter=;']),
        ('stacked', 'a.tsv', custom, 'b.tsv', custom, ['-nd;']),
        ('tab', 'a.csv', tsv, 'b.tsv', tsv, ['-d', r'\t']),
    ):
        for target in ('-', 'out.tsv', 'out.csv', 'out.TSV', 'result.1.tsv'):
            args = [*flags, '1', left, '1', right, '--output=' + target]
            initial = {target: SENTINEL} if target == 'out.tsv' else {}
            yield 'format/' + name + '/' + target, args, {left: a, right: b}, initial
    yield 'format/space', ['1', 'a.csv', '1', 'b.csv', '--output=out name.tsv'], data, {}
    yield 'format/terminator', ['-o', '.tsv', '--', '1', '--a.tsv', '1', 'b.csv'], {'--a.tsv': tsv, 'b.csv': csv}, {}


def delimiters():
    # csv-core starts a quoted field before checking the delimiter, but
    # an in-field quote that is also the delimiter splits unquoted text.
    for name, sep, data, col, status in (
        ('quoted-reject', '"', b'"x"\n"y"\n', '3', 1),
        ('quoted', '"', b'"x"\n"y"\n', '1', 0),
        ('in-field', '"', b'k"v\n1"2\n', '2', 0),
        ('escaped', '"', b'"a""b"\n"1""2"\n', '1', 0),
        ('next-quoted', '"', b'a""b"\nx""y"\n', '2', 0),
        ('multiline', '"', b'"a\nb"\n"x\ny"\n', '1', 0),
        ('lf', '\n', b'key\n1\n', '1', 0),
        ('lf-final', '\n', b'key\n1\n', '3', 0),
        ('lf-leading', '\n', b'\n\nkey\n1\n', '4', 1),
        ('lf-quoted', '\n', b'"key"\n"1"\n', '1', 0),
        ('lf-crlf', '\n', b'key\r\n1\r\n', '1', 0),
        ('lf-cr', '\n', b'x\ny\r1\n2\r', '2', 0),
        ('cr', '\r', b'key\r1\r', '1', 0),
        ('cr-leading', '\r', b'\r\rkey\r1\r', '4', 1),
        ('cr-lf', '\r', b'key\n1\n', '1', 0),
        ('cr-crlf', '\r', b'key\r\n1\r\n', '2', 0),
        ('cr-quoted', '\r', b'"key"\r"1"\r', '1', 0),
        ('ordinary', ',', b'"k",y\r\n"1",2\r\n', '2', 0),
    ):
        yield name, ['-d', sep, col, 'a', col, 'b', '-o', 'out.tsv'], data, 'out.tsv', status

    # A literal LF in a long --name=value token makes the entire argument
    # positional. The same LF in a separately supplied value remains valid.
    for name, value, status in (
        ('lf', '\n', 1), ('lf-inner', 'test\nx', 1), ('lf-end', 'test\n', 1),
        ('lf-after-space', 'test x\ny', 1), ('lf-equals', 'a=b\nx', 1),
        ('cr', 'test\rx', 0), ('space', 'test x', 0), ('tab', 'test\tx', 0),
    ):
        yield 'output-' + name, ['1', 'a', '1', 'b', '--output=' + value], b'key\n1\n', value, status
    for name, value, status in (('lf', '\n', 1), ('space', ' ', 0), ('tab', '\t', 0), ('cr', '\r', 0)):
        yield 'delimiter-' + name, ['--delimiter=' + value, '1', 'a', '1', 'b', '-o', 'out.tsv'], b'key\n1\n', 'out.tsv', status
    yield 'separate-output', ['1', 'a', '1', 'b', '--output', 'test\nx'], b'key\n1\n', 'test\nx', 0
    yield 'separate-delimiter', ['--delimiter', '\n', '1', 'a', '1', 'b', '-o', 'out.tsv'], b'key\n1\n', 'out.tsv', 0


def seeks():
    bom = b'\xef\xbb\xbf'
    for row in (bom+b'x', b'"'+bom+b'x"', bom+b'"x"', b'\r\n'+bom+b'x',
                b'a,'+bom+b'x', bom+b'x,a', bom+bom+b'x'):
        for sep in (b'\n', b'\r\n'):
            text = (b'h,t' if b',' in row else b'h')+sep+row+sep
            for flags in ([], ['--right'], ['--full'], ['--cross'], ['-n'], ['-n','--cross']):
                yield flags, '1', text, '1', text, 0
    for row in ('x\n\ufeffy', 'x\n\ufeffx\n\ufeffx', '\ufeff\n\ufeffx', '\ufeffx\n\ufeff\nzz', '\ufeff""'):
        text = ('h\n'+row+'\n').encode()
        for flags in ([], ['--right'], ['--full'], ['--cross']):
            yield flags, '1', text, '1', text, 0
    text = b'h\n'+bom+b'\n'
    for flags in ([], ['--right'], ['--full']):
        yield flags, '1', text, '1', text, 1


def resets():
    bom = b'\xef\xbb\xbf'
    for sel, ext, left, right in [
        ('3','csv',b'h\nk\n',b'h,t,z\n'+bom+b'"x,y",k\n'),
        ('3','csv',b'h\nk\n',b'h,t,z\nv,b,k\n'+bom+b'"x,y",k\n'),
        ('2','tsv',b'h\nk\n',b'h\tt\n'+bom+b'"x",x\tk\n'),
        ('1','csv',b'x\n'+bom+b'\n',b'y\n'+bom+b'\n'),
        ('1','csv',b'x\n'+bom+b'\ny\n',b'y\n'+bom+b'\n')]:
        yield sel, ext, left, right


def mixed():
    bom = b'\xef\xbb\xbf'
    for sep in (b'\n',b'\r\n'):
        for body in (b'"a\nb"',b'"a""x\nb"',b'"a\nb"\nz',b'"a\nb"\n'+bom+b'x'):
            src = b'h'+sep+bom+body+sep
            for flags in ([],['--full'],['--right'],['--cross']):
                yield [*flags,'1','a','1','b'], src,src
    for key in (b'\xff',b'\x80\x81',b'\xf4\x8f\xbb\xbf'):
        yield ['1','a','3','b'], b'h\nk\n',key+b',t,z\n'+bom+b'"x,y",k\n'
    for flags in ([],['-d','ab']):
        for path in ('missing','-','a'):
            yield [*flags,'1',path,'"','b'],b'id\nk\n',b'id\nk\n'


def lengths():
    good = b'id,v\nk,A\nk,B\n'
    short = b'id,v\r\nk,x\r\nk\r\nk,y\r\n'
    long = b'name,s\nk,u\nk,v\nk,w,z'
    for mode in ([], ['--left'], ['--full'], ['--right'], ['--cross']):
        for header in ([], ['-n']):
            for a, b in ((short, good), (good, long), (short, long)):
                yield [*mode, *header], '1', a, '1', b, 1

    # --cross only seeks the second table after reading a valid left row.
    yield ['--cross'], '1', b'h\n', '1', short, 0
    yield ['--cross'], '1', b'h\nb,c\n', '1', short, 1
    yield ['--cross'], '', b'', '!1,2', short, 0
    # Invalid selections precede writer creation. Mode conflicts truncate it.
    yield [], 'missing', short, '1', long, 1
    yield [], '1', short, '3', long, 1
    yield [], '1,2', short, '1', long, 1
    yield ['--left', '--right'], '1', short, '1', long, 1
    yield ['--full'], '2', short, '2', good, 1

    # Positions are captured before skipping blanks, including LF in CRLF.
    bom = b'\xef\xbb\xbf'
    marker = '\U0010feff'.encode()
    for raw in (b'\n\nid,v\n\nk,x\n\nk', b'id,v\rk,x\rk',
                b'id,v\n"k","a""b\n\nc"\nk', bom+b'id,v\nk,\xff'+marker+b'\nk',
                b'id,v\n'+('k,城😀\n'.encode())+b'k', b'id,v\nk,x\n"",,',
                b'id,v\nk,x\n"open\nquote', b'id,v\n\r\n\nonly'):
        yield ['--full'], '1', raw, '1', good, 1
        yield ['--cross'], '1', good, '1', raw, 1
    for d in (';', '\t', '\r', '\n', '"'):
        end = b'\r' if d == '\n' else b'\n'
        src = (b'id,v|k,A|k|').replace(b',', d.encode()).replace(b'|', end)
        yield ['-d', d, '--full'], '1', src, '1', b'id'+end+b'k'+end, 1
    # A BOM reset during the first lookup may fail before later left rows.
    yield [], '1', b'h\nk\nk,y\n', '3', b'h,t,z\n'+bom+b'"x,y",k\n', 1
    yield [], '1', b'h\nk\nk,y\n', '3', b'h,t,z\n'+bom+b'"x,y",k\nx\n', 1
