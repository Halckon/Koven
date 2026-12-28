"""Compare literal include results with Ledger and check the rewrite's path limits."""
from pathlib import Path
import subprocess
import sys
import tempfile

app = Path(sys.argv[1]).resolve()
upstream = Path(sys.argv[2]).resolve()
source = upstream/"ledger"
reference = upstream/"bin/ledger"
failures = []


def run(exe, path):
    p = subprocess.run([exe,"--args-only","--columns=80","-f",path,"bal"],
                       cwd=source,capture_output=True,timeout=5)
    return p.returncode,p.stdout,p.stderr


def compare(path, status):
    expected = run(reference,path)
    actual = run(app,path)
    valid = expected[1] and not expected[2] if status == 0 else b"File to include was not found: " in expected[2]
    if not valid or expected[0] != status or actual != expected:
        failures.append((path.read_text(),expected,actual))


for name in ("1660.test","include-listing-cache-case.test"):
    compare(source/"test/regress"/name,1)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp).resolve()/"journals"
    journal = root/"main.dat"
    folder = root/"Assets"/"June"
    folder.mkdir(parents=True)
    (folder/"Book.dat").write_text("2024/06/01 Buy\n    A    $1\n    B\n")
    for child in ("Assets/June/Book.dat","assets/June/Book.dat","Assets/june/Book.dat",
                  "Assets/June/book.dat","Assets/June/Missing.dat","Missing/Book.dat"):
        journal.write_text("; test\ninclude "+child+"\n")
        compare(journal,0 if child == "Assets/June/Book.dat" else 1)

    # The rewrite accepts only regular files beneath the journal's directory.
    (root.parent/"Book.dat").write_bytes((folder/"Book.dat").read_bytes())
    (root/"link").symlink_to(root.parent)
    (root/"alias.dat").symlink_to(root.parent/"Book.dat")
    for child in ("../Book.dat","Assets/..","~/Book.dat",str(folder/"Book.dat"),"link/Book.dat",
                  "alias.dat","Assets/June/*.dat","Assets/June/Book.d?t","Assets/June/[B]ook.dat"):
        journal.write_text("include "+child+"\n")
        status,out,err = run(app,journal)
        if status != 64 or out or not err.startswith(b"unsupported: "):
            failures.append((child,status,out,err))

for failure in failures:
    print(failure)
sys.exit(int(bool(failures)))
