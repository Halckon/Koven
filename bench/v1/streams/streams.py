"""Replay the 33 pinned sbase cat effects and 11 explicit byte/diagnostic oracles."""
from hashlib import sha256
from pathlib import Path
import json
import os
import platform
import subprocess
import sys

sys.dont_write_bytecode = True
V1 = Path(sys.argv[1]).resolve()
CLI = Path(sys.argv[2]).resolve()
sys.path.insert(0,str(V1))
import cli_matrix

def digest(data):
    return sha256(data).hexdigest()


def describe(data):
    row = dict(length=len(data),sha256=digest(data))
    if len(data)<=100:
        row['bytes']=repr(data)
    return row


def run(exe, folder, args, raw, env, mode='pipe', prefix=b''):
    if '--bytes-to' in args:
        raise ValueError("non-native transport")
    merged=mode in ('merge','append-merge')
    dest=folder/'existing'
    def launch(target):
        p=subprocess.run(['cat',*args],executable=exe,env=env,cwd=folder,input=raw,
                         stdout=target,stderr=subprocess.STDOUT if merged else subprocess.PIPE,
                         timeout=30)
        if p.returncode<0:
            raise ValueError((exe,args,p.returncode))
        return p
    if mode.startswith('append'):
        dest.write_bytes(prefix)
        with dest.open('ab') as stream:
            p=launch(stream)
        output=dest.read_bytes()
        if not output.startswith(prefix):
            raise ValueError("existing output truncated")
    else:
        p=launch(subprocess.PIPE)
        output=p.stdout
    return p.returncode,output,p.stderr or b''


def result(tuple_):
    status,stdout,stderr=tuple_
    return dict(status=status,stdout=describe(stdout),stderr=describe(stderr))



def main():
    root = Path(sys.argv[3]).resolve()
    root.mkdir()
    env = dict(os.environ, LC_ALL='C')
    source = V1/'cat.ko'
    if digest(source.read_bytes()) != "4bf067bdead9dbad3554f19bbe30187ca1315cd41f6f680b40b70c3e87e54172":
        raise ValueError("unexpected direct cat source")
    app = root/'cat'
    subprocess.run([CLI,'build',source,'-o',app],check=True,timeout=180)
    folder=root/'inputs'
    folder.mkdir()
    (folder/'folder').mkdir()
    fixtures=cli_matrix.fixtures()
    fixtures['all']=bytes(range(256))
    fixtures['large']=bytes(range(256))*1024+b'\x00\xff'
    fixtures['-dash']=b'\x00\xffno LF'
    for name,data in fixtures.items():
        (folder/name).write_bytes(data)
    def inputs():
        return {f.name:digest(f.read_bytes()) for f in folder.iterdir() if f.is_file() and f.name!='existing'}
    initial=inputs()
    matrix=[]
    for name,flags,raw in cli_matrix.cases():
        if name!='cat':
            continue
        matrix.append((flags,describe(raw),result(run(app,folder,flags,raw,env))))
    # Hash over arguments, input, exit code, stdout and stderr of sbase 52f075d1fbaea818ae220cf90f800cde38d7fe44.
    actual=digest(json.dumps(matrix,sort_keys=True).encode())
    ok=len(matrix)==33 and actual=="276a4b2ee72c3c9a93668dcceac9e3504ce3d69ca304f77f6dd54d23ce1dc46b"
    extra={}
    a,b,raw,all_bytes=(fixtures[k] for k in ('a','b','raw','all'))
    prefix=b'preserve\x00\xff\r\n'
    missing=b'cat: open missing: No such file or directory\n'
    directory=b'cat: read folder: Is a directory\n'
    for label,flags,data,mode,expected in [
        ('stdin-byte-range',[],all_bytes,'pipe',(0,all_bytes,b'')),
        ('multi-file',['raw','-','b','all','-'],all_bytes,'pipe',(0,raw+all_bytes+b+all_bytes,b'')),
        ('option-stop',['--','-dash'],b'','pipe',(0,fixtures['-dash'],b'')),
        ('append-binary',['a','raw','-','b'],all_bytes,'append',(0,prefix+a+raw+all_bytes+b,b'')),
        ('append-empty',['empty'],b'','append',(0,prefix,b'')),
        ('missing-continue',['a','missing','raw'],b'','pipe',(1,a+raw,missing)),
        ('directory-continue',['raw','folder','b'],b'','pipe',(1,raw+b,directory)),
        ('merged-errors',['raw','missing','a','folder','b'],b'','merge',(1,raw+missing+a+directory+b,b'')),
        ('append-merged',['a','missing','-','b'],raw,'append-merge',(1,prefix+a+missing+raw+b,b'')),
        ('usage',['-n'],b'','pipe',(1,b'',b'usage: cat [-u] [file ...]\n')),
        ('file-large',['large','raw','all'],b'','pipe',(0,fixtures['large']+raw+all_bytes,b'')),
    ]:
        extra[label] = run(app,folder,flags,data,env,mode,prefix)==expected
    ok=ok and initial==inputs() and len(extra)==11 and all(extra.values())
    report=dict(host=platform.platform(),compiler=digest(CLI.read_bytes()),source=digest(source.read_bytes()),
                cases=matrix,oracle=actual,extras=extra,ok=ok)
    Path(sys.argv[4]).write_text(json.dumps(report,indent=2))
    print("cat",len(matrix),len(extra),ok)
    return int(not ok)


if __name__=='__main__':
    sys.exit(main())
