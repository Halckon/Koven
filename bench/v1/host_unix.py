"""Expose the V1 queue server to the two upstream AF_UNIX tests.

The adapter only owns a Unix listener and a local TCP connection. It
does not parse commands or replies. Tests run in ct's private directory.
"""
import os
from pathlib import Path
import re
import select
import signal
import socket
import stat
import subprocess
import sys


def bind(name):
    parent = name.parent
    if name.name!="socket" or not re.fullmatch(r"ct\.[A-Za-z0-9]{6}",parent.name):
        raise ValueError("expected an isolated ct socket")
    info = parent.lstat()
    if (parent.parent.resolve()!=Path("/tmp").resolve() or not stat.S_ISDIR(info.st_mode)
            or info.st_uid!=os.geteuid() or info.st_mode&0o077):
        raise ValueError("not a private ct directory")
    if os.path.lexists(name):
        node = name.lstat()
        if not stat.S_ISSOCK(node.st_mode) or node.st_uid!=os.geteuid():
            raise ValueError("refusing to replace a non-socket")
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as probe:
            try:
                probe.connect(os.fspath(name))
            except ConnectionRefusedError:
                name.unlink()
            else:
                raise ValueError("socket still in use")
    listener = socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
    listener.bind(os.fspath(name))
    listener.listen(1)
    return listener


def stop(*_):
    raise SystemExit(0)


def main(app, name, limit):
    signal.signal(signal.SIGTERM,stop)
    with bind(Path(name)) as listener:
        with subprocess.Popen([app,"jobs","--serve",limit],stdout=subprocess.PIPE) as service:
            try:
                if not select.select([service.stdout],[],[],5)[0]:
                    raise TimeoutError("listener")
                port = int(service.stdout.readline())
                print(port,flush=True)
                listener.settimeout(10)
                while service.poll() is None:
                    peer,_ = listener.accept()
                    with peer,socket.create_connection(("127.0.0.1",port),3) as tcp:
                        pair = {peer:tcp,tcp:peer}
                        while pair:
                            ready,_,_ = select.select(list(pair),[],[],5)
                            if not ready:
                                raise TimeoutError("socket relay")
                            for inbound in ready:
                                data = inbound.recv(65536)
                                if not data:
                                    pair.clear()
                                    break
                                pair[inbound].sendall(data)
            finally:
                signal.signal(signal.SIGTERM,signal.SIG_IGN)
                if service.poll() is None:
                    service.terminate()
                    try:
                        service.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        service.kill()


if __name__=="__main__":
    main(*sys.argv[1:])
