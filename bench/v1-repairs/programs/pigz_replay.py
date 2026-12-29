"""Run the pinned pigz make test on two prebuilt pairs and check each stage independently."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import gzip
from hashlib import sha256
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import zipfile
import zlib


REVISION = "fe4894f57739e3039a2ffc2a2a360d35e19bacbe"
LZW = "compress -f < pigz.c | ./unpigz | cmp - pigz.c"


def unpack(path):
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            if archive.namelist() != ["pigz.c"]:
                raise ValueError("unexpected ZIP entries")
            return archive.read("pigz.c")
    decode = zlib.decompress if path.suffix == ".zz" else gzip.decompress
    return decode(path.read_bytes())


def replay(work, pair, makefile, source):
    work.mkdir()
    (work / "Makefile").write_bytes(makefile)
    (work / "pigz.c").write_bytes(source)
    hashes = {}
    for name, binary in zip(("pigz", "unpigz"), pair):
        path = work / name
        shutil.copy(binary, path)
        hashes[name] = sha256(path.read_bytes()).hexdigest()
    env = dict(os.environ, TMPDIR=str(work), LC_ALL="C")
    for name in ("GZIP", "PIGZ", "MAKEFLAGS", "GNUMAKEFLAGS", "MFLAGS", "MAKEFILES"):
        env.pop(name, None)

    # -o keeps make from rebuilding either prebuilt executable. The recipe is unchanged.
    make = subprocess.run(["make", "-o", "pigz", "test"], cwd=work, env=env,
                          input=b"", capture_output=True, timeout=90)
    lines = makefile.decode().split("test: pigz\n", 1)[1].splitlines()
    recipes = [line.strip() for line in lines[:12]]
    compress = shutil.which("compress") is not None
    executed = recipes + ([LZW] if compress else [])
    if make.returncode or make.stderr or make.stdout.decode().splitlines() != executed:
        raise ValueError((work.name, "make test", make.returncode, make.stdout, make.stderr))
    if sorted(p.name for p in work.iterdir()) != ["Makefile", "pigz", "pigz.c", "unpigz"]:
        raise ValueError((work.name, "make cleanup"))

    stages = []

    def run(command, data=b""):
        proc = subprocess.run(shlex.split(command), cwd=work, env=env, input=data,
                              capture_output=True, timeout=30)
        if proc.returncode or proc.stderr:
            raise ValueError((work.name, command, proc.returncode, proc.stderr))
        stages.append([command, proc.returncode])
        return proc.stdout

    # A successful -t after a semicolon can mask a failed encoder or a stale file.
    for recipe in recipes[:5]:
        encode, check = recipe.split(" ; ")
        output = work / check.split()[-1]
        if run(encode) or unpack(output) != source or run(check):
            raise ValueError((work.name, recipe))
        output.unlink()

    # Capture each pipe stage separately. Also check the exact decoded bytes before wc.
    for recipe in recipes[5:]:
        producer, tail = recipe.split(" | ./pigz ")
        if producer.startswith("("):
            prefix, suffix = producer[1:-1].split(" | gzip ; ")
            plain, trailer = run(prefix), run(suffix)
            data = run("gzip", plain) + trailer
            expected = plain + trailer
        else:
            data = expected = run(producer)
        flags, wc, test = tail.split(" | ")
        actual = run("./pigz "+flags, data)
        count = run("cat", run(wc, actual)).decode().strip()
        if actual != expected or run(test.replace("`cat`", count)):
            raise ValueError((work.name, recipe))

    if compress:
        decoded = run("./unpigz", run("compress -f", source))
        if decoded != source or run("cmp - pigz.c", decoded):
            raise ValueError((work.name, LZW))
    if (work / "pigz.c").read_bytes() != source:
        raise ValueError((work.name, "changed source"))
    return dict(binaries=hashes, make_exit=make.returncode, recipes=executed, stages=stages,
                skipped=[] if compress else [LZW+" (compress unavailable)"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("pigz_repo", "candidate", "unpigz", "report"):
        parser.add_argument(key, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    repo = args.pigz_repo
    if args.report.exists() or args.report.is_relative_to(repo):
        parser.error("use a new report path outside the pigz checkout")
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo).decode().strip() != REVISION:
        raise ValueError("pigz revision")
    makefile, source = [subprocess.check_output(["git", "show", REVISION+":"+path], cwd=repo)
                        for path in ("Makefile", "pigz.c")]
    pairs = dict(reference=(repo / "pigz", repo / "unpigz"), candidate=(args.candidate, args.unpigz))
    with tempfile.TemporaryDirectory(dir=args.report.parent) as tmp, ThreadPoolExecutor(2) as pool:
        futures = {name: pool.submit(replay, Path(tmp) / name, pair, makefile, source)
                   for name, pair in pairs.items()}
        results = {name: future.result() for name, future in futures.items()}
    report = dict(revision=REVISION, source=sha256(source).hexdigest(), makefile=sha256(makefile).hexdigest(),
                  **results)
    with args.report.open("x") as out:
        json.dump(report, out, indent=2, sort_keys=True)
        out.write("\n")
    for name, result in results.items():
        print(name, "make test", len(result["recipes"]), "independent stages", len(result["stages"]),
              "skipped", result["skipped"])


if __name__ == "__main__":
    main()
