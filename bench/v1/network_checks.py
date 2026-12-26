"""Socket-level checks beyond assertions exposed by the upstream test drivers."""
from hashlib import sha256
import http.client
import socket
import time

from services import ephemeral, server


def packet(stream):
    head = stream.readline()
    if not head.endswith(b"\r\n"):
        raise ValueError(head)
    tokens = head.rstrip().split()
    if tokens[0] not in (b"RESERVED",b"FOUND",b"OK"):
        return head
    body = stream.read(int(tokens[-1])+2)
    if len(body) != int(tokens[-1])+2 or not body.endswith(b"\r\n"):
        raise ValueError("incomplete frame")
    return head+body


def queue_transcript(sock):
    # Two full frames in one write, then a split header and a body larger
    # than the socket scratch area after adding the CRLF terminator.
    payload = bytes(range(256))*255+b"\0\r\n"+b"x"*252
    smaller = b"\0\xff\r\n"
    transcript = []
    with sock.makefile("rb") as src:
        sock.sendall(b"put 5 0 90 4\r\n"+smaller+b"\r\npeek-ready\r\n")
        transcript.extend([packet(src),packet(src)])
        header = f"put 1 0 90 {len(payload)}\r\n".encode()
        for chunk in (header[:5], header[5:]+payload[:17], payload[17:], b"\r", b"\n"):
            sock.sendall(chunk)
        transcript.append(packet(src))
        for cmd in ("reserve","touch 2","bury 2 4","kick-job 2","reserve-job 2","release 2 10 0",
                    "reserve","delete 1","reserve","delete 2","reserve-with-timeout 0"):
            sock.sendall(cmd.encode()+b"\r\n")
            transcript.append(packet(src))
        sock.sendall(b"stats\r\n")
        raw = packet(src).split(b"\r\n",1)[1]
        fields = dict(line.split(b": ",1) for line in raw.splitlines() if b": " in line)
        keys = ("total-jobs","current-jobs-ready","current-jobs-reserved","current-jobs-delayed","current-jobs-buried",
                "cmd-put","cmd-delete","cmd-touch","cmd-bury","cmd-release","max-job-size","current-connections")
        stats = {k:int(fields[k.encode()]) for k in keys}
    if (transcript[1] != b"FOUND 1 4\r\n"+smaller+b"\r\n" or
            transcript[3] != b"RESERVED 2 65535\r\n"+payload+b"\r\n" or
            transcript[-1] != b"TIMED_OUT\r\n" or stats["total-jobs"] != 2):
        raise ValueError("invalid job sequence")
    return dict(frames=[sha256(x).hexdigest() for x in transcript],stats=stats)


def stats_frame(sock, reader):
    sock.sendall(b"stats\r\n")
    out = packet(reader)
    if not out.startswith(b"OK "):
        raise ValueError("missing stats")
    return dict(line.split(b": ",1) for line in out.splitlines() if b": " in line)


def abandon_waiter(sock):
    # Wait for an observable pending reservation, close that connection and
    # require the running server to release its slot before sending a job.
    with sock.makefile("rb") as reader:
        with socket.create_connection(sock.getpeername(),3) as peer:
            peer.sendall(b"reserve\r\n")
            deadline = time.monotonic()+2
            while True:
                state = stats_frame(sock, reader)
                if state[b"current-waiting"] == b"1" and state[b"current-connections"] == b"2":
                    break
                if time.monotonic() > deadline:
                    raise ValueError("reserve not observed")
                time.sleep(.01)
        deadline = time.monotonic()+2
        while True:
            state = stats_frame(sock,reader)
            if state[b"current-waiting"] == b"0" and state[b"current-connections"] == b"1":
                break
            if time.monotonic() > deadline:
                raise ValueError("leaked waiter")
            time.sleep(.01)
        sock.sendall(b"put 5 0 30 1\r\nx\r\nreserve-with-timeout 0\r\n")
        if packet(reader)!=b"INSERTED 1\r\n" or packet(reader)!=b"RESERVED 1 1\r\nx\r\n":
            raise ValueError("next job delivered to wrong waiter")
    return True


def check_limit(sock, expected, size):
    body = b"z"*size
    with sock.makefile("rb") as reader:
        stats = stats_frame(sock,reader)
        if int(stats[b"max-job-size"]) != expected:
            raise ValueError("capacity and stats disagree")
        sock.sendall(f"put 1 0 60 {size}\r\n".encode()+body+b"\r\nreserve\r\n")
        if packet(reader)!=b"INSERTED 1\r\n" or packet(reader)!=f"RESERVED 1 {size}\r\n".encode()+body+b"\r\n":
            raise ValueError("valid job rejected")
    return dict(reported=expected,accepted=size)


def queue_extra(up, root, exe):
    port = ephemeral()
    ref = up/"beanstalkd/beanstalkd"
    with server([ref,"-l","127.0.0.1","-p",str(port)],root,port) as sock:
        expected = queue_transcript(sock)
    with server([exe,"jobs","--serve"],root) as sock:
        actual = queue_transcript(sock)
    limits = []
    for command,address in (([ref,"-l","127.0.0.1","-p",str(port)],port),([exe,"jobs","--serve"],None)):
        with server(command,root,address) as sock:
            abandon_waiter(sock)
        with server([*command,*(["-z","131072"] if address else ["131072"])],root,address) as sock:
            limits.append(check_limit(sock,131072,131072))
    with server([exe,"jobs","--serve","1073741824"],root) as sock:
        cap = check_limit(sock,67108864,262144)
    return dict(reference=expected,candidate=actual,match=expected==actual and limits[0]==limits[1],
                waiter_disconnected=True,limits=limits,koven_cap=cap)


def send_chunks(sock,head,body,widths,tail=b""):
    parts = [head+b"\r\n\r\n"]
    pos = 0
    while pos<len(body):
        size = widths[(len(parts)-1)%len(widths)]
        block = body[pos:pos+size]
        pos += len(block)
        parts.append(f"{len(block):X}\r\n".encode()+block+b"\r\n")
    raw = b"".join(parts)+b"0\r\n\r\n"+tail
    for i in range(0,len(raw),8191):
        sock.sendall(raw[i:i+8191])


def upload(sock, target, widths=None):
    parts = {"sample.txt":b"one\r\ntwo\n","data.bin":bytes(range(256))*80}
    data = b""
    for name,content in parts.items():
        data += (f'--MARKER\r\nContent-Disposition: form-data; name="files"; filename="{name}"\r\n'
                 'Content-Type: application/octet-stream\r\n\r\n').encode()+content+b"\r\n"
    data += b"--MARKER--\r\n"
    head = (f"POST /upload HTTP/1.1\r\nHost: localhost\r\nContent-Length: {len(data)}\r\n"
            "Content-Type: multipart/form-data; boundary=MARKER\r\nConnection: close\r\n\r\n").encode()
    if widths:
        length = f"Content-Length: {len(data)}".encode()
        send_chunks(sock,head[:-4].replace(length,b"Transfer-Encoding: chunked"),data,widths)
    else:
        sock.sendall(head+data)
    with http.client.HTTPResponse(sock) as r:
        r.begin()
        result = (r.status,r.read())
    if result != (200,f"Uploaded 2 files, {sum(map(len,parts.values()))} bytes\n".encode()):
        raise ValueError(result)
    if {f.name:f.read_bytes() for f in target.iterdir()} != parts:
        raise ValueError("unexpected upload")
    return dict(status=result[0],body=result[1].decode(),files={k:sha256(v).hexdigest() for k,v in parts.items()})


def pipeline(sock, root, widths=None):
    raw = b"GET /a.txt HTTP/1.1\r\nHost: localhost\r\n\r\nGET /range.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    if widths:
        head,tail = raw.split(b"\r\n\r\n",1)
        send_chunks(sock,head+b"\r\nTransfer-Encoding: chunked",bytes(range(256))*65,widths,tail)
    else:
        sock.sendall(raw)
    data = []
    with sock.makefile("rb") as f:
        for name in ("a.txt","range.txt"):
            first = f.readline()
            if not first.startswith(b"HTTP/1.1 200 "):
                raise ValueError(first)
            length = None
            while line := f.readline():
                if line == b"\r\n":
                    break
                if line.lower().startswith(b"content-length:"):
                    length = int(line.partition(b":")[2])
            if length is None or length < 0:
                raise ValueError("no Content-Length")
            body = f.read(length)
            if (root/name).read_bytes() != body:
                raise ValueError(name)
            data.append(sha256(body).hexdigest())
    return data


def revalidate(sock):
    sock.sendall(b"GET /a.txt HTTP/1.1\r\nHost: localhost\r\n\r\n")
    with http.client.HTTPResponse(sock) as r:
        r.begin()
        tag = r.getheader("Etag")
        if not tag or r.status != 200 or r.read() != b"hello\n":
            raise ValueError("missing validator")
    sock.sendall(f"GET /a.txt HTTP/1.1\r\nHost: localhost\r\nIf-None-Match: {tag}\r\nConnection: close\r\n\r\n".encode())
    with http.client.HTTPResponse(sock) as r:
        r.begin()
        if r.status != 304 or r.read():
            raise ValueError("conditional response")
    return tag


def http_extra(root, up, exe):
    cases = {}
    checks = [("upload",None),("pipeline",None),("revalidate",None)]
    for widths in ([65536],[1,2,7,39,129],[16385,4,100]):
        checks.extend([("upload",widths),("pipeline",widths)])
    for name,widths in checks:
        key = name if not widths else name+"-"+"-".join(map(str,widths))
        samples = []
        for side in ("upstream","koven"):
            work = root / key / side
            uploads = work/"uploads"
            uploads.mkdir(parents=True,exist_ok=True)
            if name == "upload":
                cwd = work
            else:
                cwd = root
            port = ephemeral()
            args = [up/"bin/mongoose","-l",f"http://127.0.0.1:{port}","-d",cwd,"-v","0","-u",uploads]
            if side == "koven":
                args,port = [exe,"static"],None
                if name == "upload":
                    args.append("--uploads")
            with server(args,cwd,port) as sock:
                if name == "upload":
                    samples.append(upload(sock,uploads,widths))
                elif name == "pipeline":
                    samples.append(pipeline(sock,root,widths))
                else:
                    samples.append(revalidate(sock))
        cases[key] = dict(reference=samples[0],candidate=samples[1],
            match=samples[0]==samples[1],behavior_equal=name=="revalidate" or samples[0]==samples[1])
    return cases
