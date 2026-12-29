"""Reproduce the SSA rejection and run the isolated helper with the same input."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def run(*args):
    result = subprocess.run(args, input=b"", capture_output=True, timeout=20)
    return result.returncode,result.stdout,result.stderr


def check(cli, output):
    root = Path(__file__).resolve().parent/"probes"
    rows = {}
    for name in ("minimal","direct","alternative"):
        for project in (False, True):
            with tempfile.TemporaryDirectory() as tmp:
                work = Path(tmp)
                file = root/(name+".ko")
                args, entry = [file], []
                if project:
                    src = work/"src/app/Main.ko"
                    src.parent.mkdir(parents=True)
                    src.write_bytes(b"package app\n"+file.read_bytes())
                    manifest = work/"project.toml"
                    manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\n'
                                        'language-version = "1"\nname = "seek"\nsource-roots = ["src"]\n')
                    args,entry = ["--project",manifest],["--entry","app.main"]
                exe = work/"app"
                checked = run(cli,"check",*args)
                built = run(cli,"build",*args,*entry,"-o",exe)
                if checked!=(0,b"",b""):
                    raise ValueError(checked)
                reason = b"native object InvalidModel: frontend lowering failed with InvalidModel\n"
                error = (b"error: project build failed: " if project else b"error: native build failed: ")+reason
                if built==(0,b"",b"") and exe.is_file():
                    if name!="minimal" and run(exe)!=(0,b"e\n",b""):
                        raise ValueError(("wrong output", name))
                    outcome = "build only" if name=="minimal" else "ran"
                elif name!="alternative" and not exe.exists() and built==(1 if project else 2,b"",error):
                    outcome = "InvalidModel"
                else:
                    raise ValueError((name,built))
                key = name+("/project" if project else "/single")
                rows[key] = dict(check=checked[0],build=built[0],outcome=outcome)
                print(key,outcome)
    output.write_text(json.dumps(rows,indent=2)+"\n")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(),Path(sys.argv[2]))
