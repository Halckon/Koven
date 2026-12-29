"""Use the same decoded PNG, or the same CLI output, for each timed comparison."""
import os
import platform
import subprocess
from pathlib import Path
import sys

from record_costs import digest, invoke, linux_launcher, run_metrics, save, sha256_file, three_way


def measure(replay, upstream, previous, current, pngtest, oracle, root):
    sys.path.insert(0, str(replay))
    from png_filter_checks import IMAGES, run, stream

    root.mkdir(mode=0o700)
    os.environ.update(LC_ALL="C", TZ="UTC", TMPDIR=str(root))
    tasks = {}
    for name, (path, expected_hash) in IMAGES.items():
        image = upstream/"libpng"/path
        if sha256_file(image) != expected_hash:
            raise ValueError(("input changed", name))
        src = root/(name+".png")
        src.write_bytes(image.read_bytes())
        tasks[name] = dict(reference=[pngtest, "-m", src.name],
                           previous=[previous/"png", src.name, "pngout.png"],
                           current=[current/"png", src.name, "pngout.png"])
    (root/"data").write_bytes(bytes(range(256))*256)
    for key, args in (("raw", ["--raw", "data"]), ("hex", ["--no-names", "data"])):
        relay = [sys.executable, replay/"host_io.py"] if key == "raw" else []
        tasks[key] = dict(reference=[upstream/"bin/b3sum", *args],
                          previous=[*relay, previous/"b3sum", *args], current=[current/"b3sum", *args])
    for key, start in (("utc", "2024-01-01T12:00:00Z"), ("fraction", "2024-01-01T9:59:59.1Z")):
        args = ["-t", start, "-n", "64", "@daily"]
        tasks[key] = dict(reference=[upstream/"bin/cronexpr", *args],
                          previous=[previous/"cron", *args], current=[current/"cron", *args])

    output = root/"pngout.png"
    expected = {}
    paths = {key+"/"+side: Path(cmd[0]) for key, group in tasks.items() for side, cmd in group.items()}
    paths["raw/previous"] = previous/"b3sum"
    paths.update(oracle=oracle, python=Path(sys.executable), relay=replay/"host_io.py", data=root/"data")
    paths.update({name: root/(name+".png") for name in IMAGES})

    paths.update(driver=Path(__file__), checker=replay/"png_filter_checks.py")

    def identities():
        return {k: sha256_file(v) for k, v in paths.items()}

    hashes = identities()
    for name, group in tasks.items():
        if name in IMAGES:
            src = root/(name+".png")
            pixels = run(root, oracle, src)
            metadata, _ = stream(src.read_bytes())
        for side, cmd in group.items():
            if name == "fraction" and side == "previous":
                rejected = subprocess.run(cmd, cwd=root, capture_output=True, timeout=10)
                if (rejected.returncode, rejected.stdout, rejected.stderr) != (1, b"", b"# cronexpr: invalid time\n"):
                    raise ValueError("unexpected previous fractional-time result")
                continue
            stdout = run(root, *cmd)
            if name in IMAGES:
                if run(root, oracle, output) != pixels or stream(output.read_bytes())[0] != metadata:
                    raise ValueError(("PNG mismatch", name, side))
                result = stdout, sha256_file(output)
                output.unlink()
                if side == "current" and result != expected[name, "previous"]:
                    raise ValueError(("changed encoding", name))
            else:
                result = stdout, None
                if not stdout or (side != "reference" and result != expected[name, "reference"]):
                    raise ValueError(("stream mismatch", name, side))
            expected[name, side] = result
    launcher = linux_launcher(root) if sys.platform == "linux" else None
    receipts = {key+"/"+side: dict(stdout=digest(stdout), png=file_hash)
                for (key, side), (stdout, file_hash) in expected.items()}
    save(root/"checks.json", dict(inputs=hashes, expected=receipts, os=platform.system(),
                                  arch=platform.machine(), release=platform.release(),
                                  excluded={"fraction/previous": "unsupported timestamp"},
                                  adapter={"raw/previous": "host_io.py via --raw-to"}))
    sides = ("reference", "previous", "current")
    for batch in ("a", "b"):
        rows = []
        for turn, key, side in three_way(tasks, sides):
            if (key, side) not in expected:
                continue
            stdout, file_hash = expected[key, side]
            result = invoke(list(map(str, tasks[key][side])), root, 30, stdout, launcher=launcher)
            if not result["ok"] or (file_hash and sha256_file(output) != file_hash):
                raise ValueError((turn, key, side))
            if file_hash:
                output.unlink()
            if turn:
                rows.append(dict(case=key, side=side, turn=turn,
                                 **{k: result[k] for k in ("wall_ms", "cpu_ms", "peak_rss_kib")}))
        if identities() != hashes:
            raise ValueError("measurement inputs changed")
        stats = {}
        for key, side in expected:
            subset = [r for r in rows if r["case"] == key and r["side"] == side]
            metrics = stats[key+"/"+side] = run_metrics(subset)
            if key in ("raw", "hex"):
                metrics["input_bytes"] = (root/"data").stat().st_size
                metrics["input_MB_s"] = metrics["input_bytes"] / (1000 * metrics["wall_ms"]["median"])
        save(root/(batch+".json"), dict(samples=rows, summary=stats, inputs=hashes))
        print(batch, len(rows), "samples", [k for k, v in stats.items() if v["wall_ms"]["noise"]], flush=True)


if __name__ == "__main__":
    measure(*(Path(x).resolve() for x in sys.argv[1:]))
