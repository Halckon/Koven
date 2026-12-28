"""Interrupt a real WAL update after a successful put, before the next reply."""
from hashlib import sha256
from pathlib import Path
from select import select
import shutil
import socket
import subprocess

from queue_persistence import request, start
from services import server


def sync_failures(root, service, compiler, project):
    """Change only sync arguments in temporary builds, using real host errors."""
    tests = {
        "allocation sync": ("File.sync(file)", 'File.sync(file+(if (number > 1) ".missing" else ""))'),
        "directory sync": ("Directory.sync(this.root)",
                           'Directory.sync(this.root+(if (number > 1) "/binlog.2" else ""))'),
        "segment sync": ("File.sync(file)", 'File.sync(file+(if (this.live > 0) ".missing" else ""))'),
    }
    results = {}
    for fault, (call, injected) in tests.items():
        folder = root/(fault.replace(" ","-")+"-test")
        shutil.copytree(project,folder)
        wal = folder/"src/server/wal.ko"
        text = wal.read_text()
        marker = f'{call}\n        if ({"linked" if fault=="directory sync" else "synced"} is Err) walFailure("{fault}")'
        if text.count(marker)!=1:
            raise ValueError("unexpected sync boundary")
        wal.write_text(text.replace(marker,marker.replace(call,injected)))
        exe = folder/"service"
        subprocess.run([compiler,"build","--project",folder/"project.toml","--entry","server.run","-o",exe],
                       check=True,cwd=folder,timeout=120)
        for op in (("put","delete") if fault=="segment sync" else ("put",)):
            result = interrupt(root,exe,op,fault,reader=service)
            result.update(injected=injected,binary=sha256(exe.read_bytes()).hexdigest())
            results[fault+"-"+op] = result
    return results


def interrupt(root: Path, service: Path, operation: str, fault: str, reader=None):
    folder = root/(fault+"-"+operation)
    folder.mkdir()
    path = folder/"binlog.1"
    saved = folder/"saved"
    damaged = fault in ("missing","short")
    size = "256" if fault in ("allocation sync","directory sync") else "4096"
    argv = [service, "jobs", "--serve", "65535", "--wal", folder, size]
    command = {"put": b"put 2 0 60 1\r\nb", "delete": b"delete 1"}[operation]
    # services.server normally terminates the child itself. Here we need
    # to distinguish a WAL failure exit from a crash or an open connection.
    with subprocess.Popen(argv, cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
        try:
            if not select([child.stdout], [], [], 5)[0]:
                raise TimeoutError("no listener")
            port = int(child.stdout.readline())
            with socket.create_connection(("127.0.0.1", port), 3) as sock, sock.makefile("rb") as stream:
                request(sock, stream, b"put 1 0 60 1\r\na", b"INSERTED 1")
                previous = path.read_bytes()
                if damaged:
                    path.rename(saved)
                # Leave just the version header and the first committed record.
                if fault == "short":
                    path.write_bytes(previous[:98])
                if fault == "fits":
                    # Shorter than capacity, but the second full record fits.
                    path.write_bytes(previous[:192])
                    request(sock, stream, b"put 2 0 60 1\r\nb", b"INSERTED 2")
                    if len(path.read_bytes()) != 192:
                        raise ValueError("in-bounds update extended the file")
                sock.sendall(command+b"\r\n")
                reply = stream.readline()
                if reply:
                    raise ValueError((operation, reply, "recreated", path.exists()))
            rc = child.wait(timeout=5)
            message = child.stderr.read()
            expected_error = "segment write" if damaged or fault=="fits" else fault
            if rc != 1 or message != f"queue log: {expected_error}\n".encode():
                raise ValueError((operation, rc, message))
        finally:
            if child.poll() is None:
                child.kill()
    if damaged:
        expected = [path] if fault == "short" else []
        if (saved.read_bytes() != previous or list(folder.glob("binlog.*")) != expected
                or expected and path.read_bytes() != previous[:98]):
            raise ValueError("damaged segment was recreated, extended or changed")
        saved.rename(path)
    if path.read_bytes()[:98] != previous[:98]:
        raise ValueError("committed prefix changed")
    # A successful positioned write followed by a sync error may still be
    # visible on restart. Record that fact without inferring power-loss safety.
    restored = []
    with start("koven",reader or service,folder) as sock, sock.makefile("rb") as stream:
        for job,body in ((1,b"a"),(2,b"b")):
            reply_on_disk = request(sock,stream,f"peek {job}".encode())
            if reply_on_disk == f"FOUND {job} 1\r\n".encode()+body+b"\r\n":
                restored.append(job)
            elif reply_on_disk != b"NOT_FOUND\r\n":
                raise ValueError(reply_on_disk)
    if fault=="fits" and (restored != [1,2] or path.stat().st_size!=192):
        raise ValueError("in-bounds second job lost, or failed delete committed")
    if fault not in ("segment sync","fits") and restored != [1]:
        raise ValueError("failed update was replayed or prior job lost")
    if fault == "segment sync" and ((operation=="put" and 1 not in restored)
                                    or (operation=="delete" and 2 in restored)):
        raise ValueError("unrelated job changed after sync failure")
    return dict(exit=rc, stderr=message.decode().strip(), reply_bytes=len(reply),
                saved_sha256=sha256(previous).hexdigest(), restored_ids=restored)


def allocation_retry(root: Path, service: Path):
    """Fail real preallocation of segment 2, then retry and cross the boundary."""
    folder = root/"retry"
    folder.mkdir()
    args = [service, "jobs", "--serve", "65535", "--wal", folder, "256"]
    path = folder/"binlog.1"
    obstacle = folder/"binlog.2"
    with server(args, folder) as sock, sock.makefile("rb") as stream:
        request(sock, stream, b"put 1 0 60 1\r\na", b"INSERTED 1")
        previous = path.read_bytes()
        obstacle.mkdir()
        request(sock, stream, b"put 2 0 60 1\r\nb", b"OUT_OF_MEMORY")
        request(sock, stream, b"peek 2", b"NOT_FOUND")
        if path.read_bytes() != previous:
            raise ValueError("failed allocation changed a committed segment")
        obstacle.rmdir()
        # Model the incomplete header a failed write can leave. A restart
        # must reject this copy. A retry in the live writer can repair it.
        obstacle.write_bytes(b"\x07\0")
        broken = root/"partial-reservation"
        shutil.copytree(folder,broken)
        stopped = subprocess.run([service, "jobs", "--serve", "65535", "--wal", broken, "256"],
                                 cwd=broken,capture_output=True,timeout=5)
        if (stopped.returncode != 1 or stopped.stderr != b"queue log: incomplete record\n"
                or (broken/"binlog.1").read_bytes() != previous
                or (broken/"binlog.2").read_bytes() != b"\x07\0" or len(list(broken.iterdir())) != 2):
            raise ValueError("unexpected recovery of partial reservation")
        request(sock, stream, b"put 3 0 60 1\r\nc", b"INSERTED 3")
        if obstacle.read_bytes() != b"\x07"+bytes(255):
            raise ValueError("retry reused a partial segment")
        request(sock, stream, b"put 4 0 60 1\r\nd", b"INSERTED 4")
    if path.read_bytes()[:98] != previous[:98] or not obstacle.is_file():
        raise ValueError("retry changed the committed prefix or failed to roll over")
    with server(args, folder) as sock, sock.makefile("rb") as stream:
        request(sock, stream, b"peek 1", b"FOUND 1 1\r\na")
        request(sock, stream, b"peek 2", b"NOT_FOUND")
        request(sock, stream, b"peek 3", b"FOUND 3 1\r\nc")
        request(sock, stream, b"peek 4", b"FOUND 4 1\r\nd")
    return dict(failed_id=2, response="OUT_OF_MEMORY", restored_ids=[1,3,4],
                simulated_partial_restart=stopped.stderr.decode().strip(), retried_segment_bytes=256)


def boundary(root: Path, service: Path):
    """A one-byte job and its deletion fit exactly after the v7 header."""
    folder = root/"boundary"
    folder.mkdir()
    segment = folder/"binlog.1"
    size = 4 + 94 + 84
    args = [service, "jobs", "--serve", "65535", "--wal", folder, str(size)]
    with server(args, folder) as sock, sock.makefile("rb") as stream:
        request(sock, stream, b"put 1 0 60 1\r\na", b"INSERTED 1")
        first = segment.read_bytes()
        if (first[:4] != b"\x07\0\0\0" or first[95:98] != b"a\r\n" or first[98:] != bytes(84)):
            raise ValueError("first record shifted or unreserved tail")
        request(sock, stream, b"delete 1", b"DELETED")
        full = segment.read_bytes()
        if (len(full) != size or full[:98] != first[:98] or full[98:110] != bytes(4)+(1).to_bytes(8,"little")
                or full[178] != 0 or (folder/"binlog.2").exists()):
            raise ValueError("misplaced last short record")
        request(sock, stream, b"put 2 0 60 1\r\nb", b"INSERTED 2")
        second = (folder/"binlog.2").read_bytes()
        if segment.read_bytes() != full or second[:4] != first[:4] or second[95:] != b"b\r\n"+bytes(84):
            raise ValueError("rollover changed an existing segment or moved the next record")
    with server(args, folder) as sock, sock.makefile("rb") as stream:
        request(sock, stream, b"peek 1", b"NOT_FOUND")
        request(sock, stream, b"peek 2", b"FOUND 2 1\r\nb")
    return dict(segment=size, restored_ids=[2])


def tear(root, service, compiler, project, upstream, label):
    """A partial ID or a missing state byte must not delete an acknowledged job."""
    full = label == "torn-put"
    publish = label == "publish"
    folder = root/(label+"-writer")
    shutil.copytree(project,folder)
    wal = folder/"src/server/wal.ko"
    text = wal.read_text()
    if "File.writeBytesAt(" not in text:
        raise ValueError("missing positioned write")
    # A short update reaches body_size but not state. For the 257th full
    # record, stop after one byte of the ID following the default tube.
    stop = 84 if publish else (12 if full else 40)
    match = "data.size == 94 && data[11] == 1u && data[12] == 1u" if full else "data.size == 84"
    if publish:
        # Fail just the one-byte publication of the second record.
        text = text.replace("File.writeBytesAt(file,start.toLong(),flag)",
                            "File.writeBytesAt(file,if (start == 4) 4L else -1L,flag)")
        wal.write_text(text)
    else:
        wal.write_text(text.replace("File.writeBytesAt(","tornWrite(")+"""
fun tornWrite(file: String, offset: Long, data: Array<UByte>): Result<Unit,IoError> {
    if (!(MATCH)) return File.writeBytesAt(file,offset,data)
    val prefix = copy(data,0,STOP)
    val wrote = File.writeBytesAt(file,offset,prefix)
    if (wrote is Err) walFailure("prefix write")
    return File.writeBytesAt(file,-1L,data)
}
""".replace("MATCH",match).replace("STOP",str(stop)))
    exe = folder/"service"
    subprocess.run([compiler,"build","--project",folder/"project.toml","--entry","server.run","-o",exe],
                   check=True,cwd=folder,timeout=120)
    logs = root/label
    logs.mkdir()
    path = logs/"binlog.1"
    capacity = "65536" if full else "4096"
    args = [exe,"jobs","--serve","65535","--wal",logs,capacity]
    with subprocess.Popen(args,cwd=logs,stdout=subprocess.PIPE,stderr=subprocess.PIPE) as child:
        try:
            if not select([child.stdout],[],[],5)[0]:
                raise TimeoutError("no listener")
            port = int(child.stdout.readline())
            with socket.create_connection(("127.0.0.1",port),3) as sock, sock.makefile("rb") as stream:
                request(sock,stream,b"put 1 0 60 1\r\na",b"INSERTED 1")
                if full:
                    for i in range(2,257):
                        request(sock,stream,b"put 2 0 60 1\r\nb",f"INSERTED {i}".encode())
                else:
                    request(sock,stream,b"reserve",b"RESERVED 1 1\r\na")
                before = path.read_bytes()
                sock.sendall(b"put 2 0 60 1\r\nc\r\n" if full else b"bury 1 8\r\n")
                error = b"segment publish" if publish else b"segment write"
                if stream.readline() or child.wait(timeout=5)!=1 or child.stderr.read()!=b"queue log: "+error+b"\n":
                    raise ValueError("torn record was acknowledged or failed unexpectedly")
        finally:
            if child.poll() is None:
                child.kill()
    image = path.read_bytes()
    pos = 4+94*(256 if full else 1)
    job = pos+(11 if full else 4)
    if (image[:pos]!=before[:pos] or image[pos+stop:]!=before[pos+stop:]
            or image[job:job+8]!=(1).to_bytes(8,"little")
            or image[pos]!=255 or image[job+76]!=(3 if publish else 0)
            or not full and image[job+32:job+36]!=(3).to_bytes(4,"little")):
        raise ValueError("unexpected partial record")
    if upstream:
        copy = root/(label+"-upstream")
        shutil.copytree(logs,copy)
        with start("upstream",upstream,copy) as sock, sock.makefile("rb") as stream:
            request(sock,stream,b"peek 1",b"FOUND 1 1\r\na")
            if full:
                request(sock,stream,b"peek 256",b"FOUND 256 1\r\nb")
                request(sock,stream,b"peek 257",b"NOT_FOUND")
    # Koven must reject this interrupted record without adding a segment.
    args[0] = service
    stopped = subprocess.run(args,cwd=logs,capture_output=True,timeout=5)
    if (stopped.returncode!=1 or stopped.stderr!=b"queue log: invalid name length\n"
            or path.read_bytes()!=image or list(logs.iterdir())!=[path]):
        raise ValueError("unexpected recovery of interrupted record")
    return dict(prefix_bytes=stop,reply_bytes=0,write_error=error.decode(),error=stopped.stderr.decode().strip(),
                upstream_restored=1 if upstream else None,binary=sha256(exe.read_bytes()).hexdigest())
