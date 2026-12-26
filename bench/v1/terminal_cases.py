"""Drive Kilo and the Bubble Tea timer in isolated 80x25 pseudo-terminals."""
from hashlib import sha256
import os
from pathlib import Path
import pty
import random
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import termios
import time
import tty

from baseline import HERE, REV, build, frozen, sha256_file
from bench_run import rusage_maxrss_bytes, write_json_atomic
from check import execute


RELAY = HERE/"host_tty.py"
GO = HERE/"fixtures/timer/trace.go"
SAVE = b"\x13\x11"
HELP = b"HELP:"
TIMER = b"Exiting in "
ESC = b"\x1b["
LEFT,RIGHT,UP,DOWN = (ESC+x for x in (b"D",b"C",b"A",b"B"))


def visible(data):
    """Reconstruct the three timer rows when a renderer patches only a suffix."""
    lines = [list(" "*80) for _ in range(25)]
    row = col = 0
    for token in re.findall(r"\x1b\[[0-?]*[ -/]*[@-~]|[^\x1b]",data.decode(errors="replace")):
        if token.startswith("\x1b["):
            args = token[2:-1]
            op = token[-1]
            if not re.fullmatch("[0-9;]*",args):
                continue
            nums = [int(x or 0) for x in args.split(";")]
            n = nums[0] or 1
            if op in ("H","f"):
                row,col = n-1,(nums[1] or 1)-1 if len(nums)>1 else 0
            elif op == "G":
                col = n-1
            elif op in "AB":
                row += n if op=="B" else -n
            elif op in "CD":
                col += n if op=="C" else -n
            elif op in "KJ":
                first = 0 if nums[0] == 2 else col
                lines[row][first:] = [" "]*(80-first)
                if op == "J":
                    for r in range(0 if nums[0] == 2 else row+1,25):
                        lines[r] = list(" "*80)
            elif op == "X":
                for i in range(col,min(col+n,80)):
                    lines[row][i] = " "
        elif token == "\r":
            col = 0
        elif token == "\n":
            row += 1
        elif token == "\b":
            col -= 1
        elif token.isprintable():
            lines[row][col] = token
            col += 1
        row,col = max(0,min(row,24)),max(0,min(col,79))
    return "\n".join("".join(r).rstrip() for r in lines).encode()


def observed(marker, capture, cursor):
    """Do not mistake old HELP text or the 5s suffix in 4.995s for a new frame."""
    if len(capture) <= cursor:
        return False
    if marker == b"@resized":
        for frame in bytes(capture[cursor:]).split(ESC+b"?25l")[1:]:
            if (frame.count(b"\r\n")==17 and ESC+b"?25h" in frame and
                    re.search(rb"\x1b\[7m[^\x1b\r\n]{65}\x1b\[0m",frame)):
                return True
        return False
    if marker in (b"@elapsed",b"@paused",b"@reset",b"start",b"stop"):
        screen = visible(capture)
        if marker in (b"start",b"stop"):
            return b"s "+marker in screen
        if marker == b"@reset":
            return b"s start" in screen and bool(re.search(rb"Exiting in 5s(?:\s|$)",screen))
        elapsed = bool(re.search(rb"Exiting in 4\.\d+s(?:\s|$)",screen))
        return elapsed and (marker == b"@elapsed" or b"s start" in screen)
    return capture.find(marker,cursor) >= 0


def terminal(argv, root, actions, *, deadline=12, busy=False, prepared=False):
    # Each action runs only when the preceding screen contains its marker.
    master,slave = pty.openpty()
    try:
        termios.tcsetwinsize(slave,(25,80))
        # For the relay cost control only, provide an already-raw PTY
        # and the Koven input protocol. This cannot establish TTY support.
        if prepared:
            tty.setraw(slave)
        before = termios.tcgetattr(slave)
        capture = bytearray()
        start = time.perf_counter_ns()
        with subprocess.Popen(argv,cwd=root,stdin=slave,stdout=slave,stderr=slave,
                env=dict(os.environ,TERM="xterm-256color"),start_new_session=True) as app:
            status = None
            try:
                if prepared and argv[1] == "kilo":
                    if os.write(master,b"W 25 80\n") != 8:
                        raise ValueError("incomplete initial window")
                cursor = 0
                step = 0
                first = last_input = None
                sent = 0
                next_key = start
                while True:
                    if (time.perf_counter_ns()-start) > deadline*1e9:
                        raise TimeoutError((argv,step,bytes(capture[-130:])))
                    if busy and first and time.perf_counter_ns() >= next_key and step==1:
                        sent += os.write(master,b"x")
                        next_key = time.perf_counter_ns()+400000
                    ready = select.select([master],[],[],.0004 if busy else .001)[0]
                    if ready:
                        capture.extend(os.read(master,65536))
                    if ready and step < len(actions) and observed(actions[step][0],capture,cursor):
                        marker,keys = actions[step]
                        if first is None:
                            first = time.perf_counter_ns()
                        cursor = len(capture)
                        if isinstance(keys,tuple):
                            termios.tcsetwinsize(slave,keys)
                            os.kill(app.pid,signal.SIGWINCH)
                        elif keys:
                            last_input = time.perf_counter_ns()
                            if prepared:
                                keys = b"K "+keys.hex().encode()+b"\n"
                            if os.write(master,keys) != len(keys):
                                raise ValueError("incomplete PTY input")
                        step += 1
                    pid,code,usage = os.wait4(app.pid,os.WNOHANG)
                    if pid:
                        app.returncode = os.waitstatus_to_exitcode(code)
                        status = app.returncode
                        break
                stop = time.perf_counter_ns()
                while select.select([master],[],[],0)[0]:
                    capture.extend(os.read(master,65536))
                # A final message can arrive during process teardown.
                if step+1 == len(actions) and not actions[-1][1] and observed(actions[-1][0],capture,cursor):
                    step += 1
                after = termios.tcgetattr(slave)
                return dict(exit=status,steps=step,all_steps=step==len(actions),restored=before==after,
                    changed=[i for i,(x,y) in enumerate(zip(before,after)) if x!=y],
                    flag_deltas=[x^y for x,y in zip(before[:4],after[:4])],
                    output=sha256(capture).hexdigest(),bytes=len(capture),
                    busy_keys=sent,after_input_ms=(stop-last_input)/1e6 if last_input else None,
                    first_ms=(first-start)/1e6 if first is not None else None,wall_ms=(stop-start)/1e6,
                    cpu_ms=(usage.ru_utime+usage.ru_stime)*1000,peak_rss_kib=rusage_maxrss_bytes(usage.ru_maxrss)/1024),bytes(capture)
            finally:
                if status is None:
                    try:
                        os.killpg(app.pid,signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    app.wait()
    finally:
        os.close(master)
        os.close(slave)


def editor_inputs():
    for name,source,keys in (
        ("simple",b"",b"abc\x7fd"), ("newline",b"",b"abc\rdef\rghi"),
        ("join",b"one\ntwo\n",DOWN+b"\x7f!"), ("split",b"1234\n",RIGHT*2+b"\r"),
        ("start",b"1234",b"\rabc"), ("ctrl-h",b"",b"abc\x08z"),
        ("middle",b"one\ntwo\n",RIGHT*2+LEFT+b"A"+DOWN+b"B"),
        ("delete",b"one\ntwo\n",RIGHT*3+ESC+b"3~"), ("tab",b"",b"ab\tcd"),
        ("carriage",b"one\r\ntwo\r\n",b"x"), ("ignore",b"",b"a\x03b\x0cc"),
        ("unicode",b"", "你好, Koven".encode()), ("find",b"abc\nhellox\n",b"\x06hello\r!"),
        ("find-next",b"key a\nkey b\n",b"\x06key"+DOWN+b"\r!"),
        ("find-previous",b"key a\nkey b\n",b"\x06key"+UP+b"\r!"),
        ("c-source",b'int main() { return 17; }\n',b'// demo\r'),
        ("page-down",b"row\n"*90,ESC+b"6~X"), ("page-up",b"row\n"*90,ESC+b"6~"+ESC+b"5~X"),
        ("long",b"",b"abcdefghij"*17+LEFT*10+b"Z"),
        ("multisave",b"",b"1\x132\x133"),("empty",b"",b""),
    ):
        yield name,source,[(HELP,keys+SAVE)]
    yield "quit-without-save",b"unchanged\n",[(HELP,b"A\x11"),(b"WARNING!!!",b"\x11"*3)]
    yield "resize",b"line\n",[(HELP,(18,65)),(b"@resized",b"Y"+SAVE)]


def command(up,exe,name,side):
    if side == "reference":
        return [up/"bin"/("kilo" if name == "kilo" else "timer")]
    return [sys.executable,RELAY,exe,"kilo" if name == "kilo" else "timer-live"]


def editor_pair(root,up,exe,name,data,actions):
    receipt = {}
    contents = []
    for side in ("reference","candidate"):
        doc = root/("edit.c" if name=="c-source" else "edit.txt")
        doc.write_bytes(data)
        result,buf = terminal([*command(up,exe,"kilo",side),doc.name],root,actions)
        saved = doc.read_bytes()
        result.update(saved=sha256(saved).hexdigest(),saved_len=len(saved),ansi=ESC+b"?25l" in buf and ESC+b"?25h" in buf,
                      dirty=b"(modified)" in buf,search=b"Search:" in buf,
                      syntax=b"\x1b[32m" in buf and b"\x1b[31m" in buf,write_message=b"bytes written on disk" in buf)
        receipt[side] = result
        contents.append(saved)
    ok = all(x["all_steps"] and x["ansi"] and x["exit"] == 0 for x in receipt.values())
    if name == "c-source":
        ok &= all(x["syntax"] for x in receipt.values())
    if name.startswith("find"):
        ok &= all(x["search"] for x in receipt.values())
    if name == "quit-without-save":
        ok &= all(d == data for d in contents)
    else:
        ok &= all(x["write_message"] for x in receipt.values())
    receipt.update(match=bool(ok and contents[0]==contents[1]),source=sha256(data).hexdigest(),
                   keys=sha256(repr(actions).encode()).hexdigest())
    if not receipt["match"]:
        print(name,[v[:66] for v in contents],receipt,flush=True)
    return receipt


def timer_inputs():
    yield "quit",[(TIMER,b"q")]
    yield "pause",[(TIMER,b"s"),(b"start",b"q")]
    yield "restart",[(TIMER,b"s"),(b"start",b"s"),(b"stop",b"q")]
    yield "reset",[(b"@elapsed",b"s"),(b"@paused",b"r"),(b"@reset",b"q")]
    yield "cancel",[(TIMER,b"\x03")]
    yield "timeout",[(TIMER,b""),(b"All done!",b"")]


def traces():
    for s in ("tick s tick r tick s tick q tick","tick other tick q","r s s r ctrl+c","other x s x r q",
              "tick "*5002, "s "+"tick "*5001+"s tick"):
        yield s.strip()
    rng = random.Random(1416)
    for _ in range(60):
        seq = rng.choices(["tick","s","r","other","x"],weights=[7,2,1,1,1],k=50)
        yield " ".join(seq+["q"])


def trace_oracle(up,out):
    # Keep the actual constructor, View and Update methods. Substitute only
    # the event source for a deterministic sequence of ticks and keystrokes.
    main = up/"bubbletea/examples/timer/main.go"
    text = main.read_text()
    if text.count("func main() {") != 1 or text.count("tea.NewProgram(m).Run()") != 1:
        raise ValueError("timer example changed")
    code = text.split("if _, err := tea.NewProgram(m).Run()")[0]
    code = code.replace("func main() {","func initModel() model {").replace('\t"fmt"\n','').replace('\t"os"\n','')
    (out/"timer.go").write_text(code+"return m\n}\n")
    shutil.copy(GO,out)
    subprocess.run(["go","build","-mod=readonly","-o",out/"trace",out/"timer.go",out/"trace.go"],
                   cwd=main.parent,check=True)
    return {p.name:sha256_file(p) for p in (main,GO,out/"trace",out/"timer.go",main.parent.parent/"go.mod")}


def main():
    work = Path(sys.argv[1]).resolve()
    up = work/"upstream"
    out = Path(tempfile.mkdtemp(dir=work,prefix="terminal-suite-"))
    print(out,flush=True)
    exe,k = out/"events",frozen(work)
    report = dict(revision=REV,compiler=sha256_file(k),source=build(k,"events",exe),binary=sha256_file(exe),
        relay=sha256_file(RELAY),driver=sha256_file(Path(__file__)),kilo=sha256_file(up/"bin/kilo"),
        timer=sha256_file(up/"bin/timer"),oracle=trace_oracle(up,out),cases={},traces=[])
    for words in traces():
        data = (words+"\n").encode()
        a,b = execute([out/"trace"],data),execute([exe,"timer-trace"],data)
        if a[0] or a[2] or not a[1]:
            raise ValueError(("bad oracle",a))
        report["traces"].append(dict(input=sha256(data).hexdigest(),match=a==b,
            reference=sha256(a[1]).hexdigest(),candidate=sha256(b[1]).hexdigest(),steps=len(a[1].splitlines())))
    print("traces",sum(x["match"] for x in report["traces"]),"/",len(report["traces"]),flush=True)
    cases = report["cases"]
    for name,source,actions in editor_inputs():
        try:
            cases["kilo/"+name] = editor_pair(out,up,exe,name,source,actions)
        except TimeoutError as exc:
            print("kilo",name,exc,flush=True)
            cases["kilo/"+name] = dict(match=False,timeout=str(exc))
    print("kilo",sum(x["match"] for x in cases.values()),"/",len(cases),flush=True)
    for name,actions in timer_inputs():
        entry = {}
        for side in ("reference","candidate"):
            try:
                row,buf = terminal(command(up,exe,"timer",side),out,actions)
                row["timeout_message"] = b"All done!" in buf
                row["ok"] = row["exit"] == 0 and row["all_steps"] and row["timeout_message"] == (name=="timeout")
                entry[side] = row
            except TimeoutError as exc:
                entry[side] = dict(ok=False,timeout=str(exc))
                print("timer",name,side,exc,flush=True)
        entry["match"] = all(x["ok"] for x in entry.values())
        cases["timer/"+name] = entry
        print(name,entry["match"],flush=True)
    # Continuous keyboard input must not starve the monotonic timer.
    try:
        busy,buf = terminal(command(up,exe,"timer","candidate"),out,
                            [(TIMER,b""),(b"All done!",b"")],busy=True,deadline=7)
        busy["ok"] = (not busy["exit"] and busy["all_steps"] and busy["restored"] and
                      busy["busy_keys"] > 5000 and 4800 <= busy["wall_ms"] <= 6500)
    except TimeoutError as exc:
        busy = dict(ok=False,timeout=str(exc))
    print("busy",busy)
    report["continuous_keys"] = busy
    report["terminal_restore"] = {side:sum(x.get(side,{}).get("restored",False) for x in cases.values())
                                  for side in ("reference","candidate")}
    print("restored",report["terminal_restore"])
    write_json_atomic(out/"comparison.json",report)
    print("PTY",sum(x["match"] for x in cases.values()),"/",len(cases))
    return int(not busy["ok"] or len(cases)!=29 or len(report["traces"])!=66 or report["terminal_restore"]["candidate"]!=len(cases)
               or any(not x["match"] for x in [*cases.values(),*report["traces"]]))


if __name__ == "__main__":
    sys.exit(main())
