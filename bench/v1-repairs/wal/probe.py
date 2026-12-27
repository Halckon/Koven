"""Run only in an isolated directory. No sockets, network, or external packages."""
import argparse
from pathlib import Path
from hashlib import sha256
from collections import Counter
from tempfile import mkdtemp
import json
import os
import platform
import shutil
import subprocess
import time

ENTRY = """package server
import koven.system.exitProcess

// Use the production restoration and mutation paths without opening a socket.
public fun walCost(args: Array<String>): Unit {
    if (args.size != 3) exitProcess(2)
    val count = unsigned(args[1]).toInt()
    val width = unsigned(args[2]).toInt()
    var q = queue(65535L,false)
    restore(&q,arrayOf("jobs","--serve","65535","--wal",".",args[0].clone()))
    if (q.jobs.size != 0) exitProcess(3)
    var id = 1
    while (id <= count) {
        val seed = id
        val data = Array<UByte>(width) { offset -> ((seed+offset)%256).toUByte() }
        val answer = q.insert(0,id.toLong(),0L,60L,data)
        if (answer != id || !q.present(id-1)) exitProcess(4)
        println("INSERTED ${answer}")
        id = id+1
    }
    id = 1
    while (id <= count) {
        val answer = q.change(id-1,"delete",0,0L,0L)
        if (answer != "DELETED" || q.present(id-1)) exitProcess(5)
        println(answer)
        id = id+1
    }
    if (q.log.live != 0) exitProcess(6)
}
"""
COUNT = 64
REPEATS = 3
CASES = [(512,32), (4096,32), (65536,32), (4096,0), (4096,128), (4096,1024)]


def sha(p):
    return sha256(p.read_bytes()).hexdigest()


def sources(folder):
    return {str(p.relative_to(folder)):sha(p) for p in sorted(folder.rglob('*'))
            if p.is_file() and p.suffix in ('.ko','.toml')}


def after(code, line, *events):
    if code.count(line) != 1:
        raise ValueError("unexpected WAL boundary: "+line)
    return code.replace(line, ('\n        ').join((line, *events)))


def instrument(code, mode, counted):
    # The control retains the original entire-image write and uses exactly
    # the candidate's policy for file and directory sync.
    if mode=="control":
        code=after(code,'if (!persist(this.path(number),blank)) return false',
                   'val file = this.path(number)', 'val synced = File.sync(file)',
                   'if (synced is Err) walFailure("allocation sync")',
                   'val linked = Directory.sync(this.root)',
                   'if (linked is Err) walFailure("directory sync")')
        code=after(code,'if (!persist(this.path(segment),this.image)) walFailure("segment write")',
                   'val file = this.path(segment)', 'val synced = File.sync(file)',
                   'if (synced is Err) walFailure("segment sync")')
    expected = {'File.writeBytes(':1, 'File.writeBytesAt(':2*int(mode=="candidate"),
                'Directory.sync(this.root)':int(mode!="original"), 'File.sync(file)':2*int(mode!="original")}
    if any(code.count(token)!=count for token,count in expected.items()):
        raise ValueError("unexpected write or sync paths")
    if not counted:
        return code
    if mode=="candidate":
        code=after(code,'val result = File.writeBytes(file,blank)',
                   'if (result is Ok) println("W ${file} ${blank.size}")')
        code=after(code,'val result = File.writeBytesAt(file,start.toLong(),data)',
                   'if (result is Ok) println("P ${file} ${start} ${data.size}")')
        code=after(code,'val published = File.writeBytesAt(file,start.toLong(),flag)',
                   'if (published is Ok) println("C ${file} ${start} ${flag.size}")')
    else:
        code=after(code,'val result = File.writeBytes(file,data)',
                   'if (result is Ok) println("W ${file} ${data.size}")')
    if mode!="original":
        for name in ("allocation","segment"):
            code=after(code,f'if (synced is Err) walFailure("{name} sync")',
                       'println("F ${file}")')
        code=after(code,'if (linked is Err) walFailure("directory sync")',
                   'println("D ${this.root}")')
    code=after(code,'this.last = number','println("A ${number}")')
    return after(code,'this.offset = start+data.size','println("R ${segment} ${data.size}")')


def build(root, label, env, source, compiler, mode):
    project = root/label
    shutil.copytree(source,project)
    if sources(project)!=sources(source):
        raise ValueError("copy changed")
    (project/'src/server/cost.ko').write_text(ENTRY)
    wal = project/'src/server/wal.ko'
    wal.write_text(instrument(wal.read_text(),mode,label=="counted"))
    binary = root/(label+'.bin')
    subprocess.run([compiler,'build','--project',project/'project.toml','--entry',
                    'server.walCost','-o',binary],check=True,env=env,cwd=root,timeout=90)
    return binary


def inspect(folder, capacity, width, begin, end):
    paths=sorted(folder.glob("binlog.*"), key=lambda f:int(f.suffix[1:]))
    frames=[]
    birth={}
    normalized=sha256()
    for number,path in enumerate(paths,1):
        image=bytearray(path.read_bytes())
        if path.name!=f'binlog.{number}' or len(image)!=capacity or image[:4]!=b'\x07\0\0\0':
            raise ValueError("segment layout")
        pos=4
        while pos+84<=len(image):
            length=int.from_bytes(image[pos:pos+4],'little')
            header=pos+4+length
            def read(offset,n):
                return int.from_bytes(image[header+offset:header+offset+n],'little')
            if length==0 and read(0,8)==0:
                break
            job=read(0,8)
            put=bool(length)
            body_size=read(32,4)
            frame_end=header+80+(body_size if put else 0)
            if (length not in (0,7) or image[pos+4:header]!=(b'default' if put else b'')
                or read(8,4)!=job or read(16,8)!=0 or read(24,8)!=60000000000
                or body_size!=width+2 or read(76,1)!=int(put) or frame_end>capacity):
                raise ValueError(("unexpected record",path,job,pos))
            if put:
                payload=bytes((job+i)%256 for i in range(width))+b'\r\n'
                if image[header+80:frame_end]!=payload:
                    raise ValueError("payload")
            stamp=read(40,8)
            if stamp%1000000 or not begin-2000000<=stamp<=end+2000000:
                raise ValueError(("timestamp",stamp,begin,end))
            if put:
                birth[job]=stamp
            elif birth.get(job)!=stamp:
                raise ValueError("delete refers to a different job")
            # Time is measured separately for each process. Every other byte
            # (including the unused segment suffix) must compare identically.
            image[header+40:header+48]=bytes(8)
            frames.append((number,pos,frame_end-pos,job,put))
            pos=frame_end
        if any(image[pos:]):
            raise ValueError("unexpected nonzero padding")
        normalized.update(image)
    if [(j,b) for _,_,_,j,b in frames]!=[(i,b) for b in (True,False) for i in range(1,COUNT+1)]:
        raise ValueError("wrong record count or order")
    return frames,normalized.hexdigest(),len(paths)


def measure(stdout, frames, capacity, segments, mode):
    sizes=Counter()
    committed=0
    replies=[]
    allocated=0
    pending=None
    publication=None
    syncs=[]
    counts=Counter()
    for line in stdout.splitlines():
        fields=line.split()
        if fields[0] in ("W","P"):
            if pending is not None:
                raise ValueError("overlapping writes")
            pending=fields
        elif fields[0]=="C":
            if pending is None or pending[0]!="P" or publication or syncs:
                raise ValueError("publication outside a positioned update")
            publication=fields
            sizes["publication"]+=int(fields[-1])
        elif fields[0] in ("F","D"):
            if pending is None:
                raise ValueError("sync without a write")
            syncs.append(fields)
            counts[fields[0]]+=1
        elif fields[0]=="A":
            allocated+=1
            if fields!=["A",str(allocated)] or pending!=["W",f"./binlog.{allocated}",str(capacity)]:
                raise ValueError("allocation out of order or wrong size")
            if syncs!=([] if mode=="original" else [["F",pending[1]],["D","."]]):
                raise ValueError("allocation sync missing or out of order")
            syncs.clear()
            sizes["allocation"]+=int(pending[-1])
            pending=None
        elif fields[0]=="R":
            num,pos,size,job,put=frames[committed]
            if num>allocated or committed!=len(replies) or fields!=["R",str(num),str(size)]:
                raise ValueError("out of order record or wrong length")
            path=f"./binlog.{num}"
            expected=["P",path,str(pos),str(size)] if mode=="candidate" else ["W",path,str(capacity)]
            marker=["C",path,str(pos),"1"] if mode=="candidate" else None
            if publication!=marker:
                raise ValueError(("wrong record publication",publication,marker))
            publication=None
            if pending!=expected:
                raise ValueError(("wrong WAL update",pending,expected))
            if syncs!=([] if mode=="original" else [["F",path]]):
                raise ValueError("record sync missing or out of order")
            syncs.clear()
            sizes["put" if put else "delete"]+=int(pending[-1])
            committed+=1
            pending=None
        else:
            replies.append(line)
            if committed!=len(replies) or pending is not None:
                raise ValueError("reply before successful persistence")
    if pending is not None or allocated!=segments or committed!=len(frames):
        raise ValueError("instrumentation differs from decoded WAL")
    return sizes,replies,counts


def sample(root, binaries, env, capacity, width, rep, mode):
    expected=[f'INSERTED {j}' for j in range(1,COUNT+1)]+['DELETED']*COUNT
    logs=[]
    for exe in binaries:
        folder=root/f'{capacity}-{width}-{rep}-{exe.stem}'
        folder.mkdir()
        start=time.time_ns()
        p=subprocess.run([exe,str(capacity),str(COUNT),str(width)],cwd=folder,env=env,
                         check=True,capture_output=True,text=True,timeout=60)
        stop=time.time_ns()
        if p.stderr:
            raise ValueError(p.stderr)
        frames,digest,segments=inspect(folder,capacity,width,start,stop)
        logs.append((frames,digest,segments))
        if exe.stem=='clean':
            answers=p.stdout.splitlines()
        else:
            sizes,answers,counts=measure(p.stdout,frames,capacity,segments,mode)
        if answers!=expected:
            raise ValueError("unexpected return values")
    if logs[0]!=logs[1]:
        raise ValueError("clean and counted logs disagree")
    put=sum(n for _,_,n,_,b in frames if b)
    delete=sum(n for _,_,n,_,b in frames if not b)
    useful=put+delete
    total=sum(sizes.values())
    return dict(segment=capacity,payload=width,segments=segments,
                put_record_bytes=put,delete_record_bytes=delete,record_bytes=useful,
                version_header_bytes=4*segments,allocation_bytes=sizes['allocation'],
                put_overwrite_bytes=sizes['put'],delete_overwrite_bytes=sizes['delete'],
                publication_bytes=sizes["publication"],
                file_syncs=counts["F"],directory_syncs=counts["D"],
                all_write_bytes=total,overwrite_ratio=round((total-sizes['allocation'])/useful,4),
                total_ratio=round(total/useful,4),normalized_wal_sha256=digest)


def run(root, source, executable, mode):
    root.mkdir()
    print(root.name,flush=True)
    env=dict(os.environ,TMPDIR=str(root))
    original=sources(source)
    compiler=sha(executable)
    binaries=[build(root,name,env,source,executable,mode) for name in ('clean','counted')]
    rows=[]
    for capacity,width in CASES:
        batches=[sample(root,binaries,env,capacity,width,i,mode) for i in range(REPEATS)]
        if any(b!=batches[0] for b in batches):
            raise ValueError("inconsistent repeated results")
        rows.append(batches[0])
        print(capacity,width,rows[-1]['record_bytes'],rows[-1]['all_write_bytes'],rows[-1]['total_ratio'],flush=True)
    if sha(executable)!=compiler or sources(source)!=original:
        raise ValueError("input changed")
    report=dict(mode=mode,host=platform.platform(),compiler_sha256=compiler,
                source_digest=sha256(json.dumps(original,sort_keys=True).encode()).hexdigest(),
                probe_sha256=sha(Path(__file__)),entry_sha256=sha256(ENTRY.encode()).hexdigest(),
                binaries={f.stem:sha(f) for f in binaries},per_run_put=COUNT,per_run_delete=COUNT,
                repetitions=REPEATS,paired_runs=len(rows)*REPEATS,checked_returns_per_variant=len(rows)*REPEATS*COUNT*2,
                normalized_bytes='64-bit birth time per record only, matched to its original job',
                unit='successful application write bytes / decoded v7 record bytes excluding segment headers',
                rows=rows)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base","old-compiler","candidate","compiler","out"):
        parser.add_argument("--"+name,type=Path,required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=True)
    root = Path(mkdtemp(dir=args.out.resolve(),prefix='cost-'))
    print(root,flush=True)
    old = run(root/'original',args.base.resolve()/'network',args.old_compiler.resolve(),'original')
    control = run(root/'control',args.base.resolve()/'network',args.compiler.resolve(),'control')
    new = run(root/'candidate',args.candidate.resolve()/'network',args.compiler.resolve(),'candidate')
    for baseline,before,after in zip(old['rows'],control['rows'],new['rows'],strict=True):
        if any(baseline[k]!=v for k,v in before.items() if k not in ('file_syncs','directory_syncs')):
            raise ValueError("control diverges from original")
        for key in ('segment','payload','segments','allocation_bytes','record_bytes','file_syncs','directory_syncs','normalized_wal_sha256'):
            if before[key]!=after[key]:
                raise ValueError(('changed WAL or reservation',key,before,after))
        # One extra byte publishes each complete record.
        if (after['publication_bytes'] != 2*COUNT
                or after['all_write_bytes'] != after['allocation_bytes'] + after['record_bytes'] + 2*COUNT
                or after['all_write_bytes'] >= before['all_write_bytes']):
            raise ValueError('unexpected amplification')
    (root/'receipt.json').write_text(json.dumps(dict(original=old,control=control,candidate=new),indent=2)+'\n')
    print('Verified',root/'receipt.json')


if __name__=='__main__':
    main()
