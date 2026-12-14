"""Offline receipts must bind the measured bytes to their inputs and stable statistics."""

import base64
import copy
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
import warnings
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from test_bench_compare import session
from bench_compare import summarize
from bench_evidence import verify_bundle
from bench_run import ROOT, load_programs, schedule


HARNESS = "f" * 40


def receipt(rounds=2):
    raw = session(rounds=rounds)
    programs = load_programs(ROOT, ["varint_loop", "map_wordfreq", "rc_graph"])
    image = "ghcr.io/halckon/koven-ci-toolchain@sha256:" + "c" * 64
    raw["collected_at"] = "2026-12-13T08:06:50+00:00"
    raw["host"].update(ci=True, image=image, runner="test (Linux/X64)", cpu="test", cpu_count=4,
                       total_ram_bytes=2**34, kernel="7.0", libc="glibc 2.43", linker_driver="/usr/bin/cc",
                       linker_version="cc 15", macos_version=None, loadavg=[0, 0, 0])
    raw["config"].update(runtime_measurement="linux-fork-wait4", timeout_seconds=60, file_cache="uncontrolled")
    raw["programs"] = {name: item.identity for name, item in programs.items()}
    samples = {(sample["round"], sample["side"]): sample for sample in raw["samples"]}
    raw["samples"] = []
    for r, name, side in schedule(list(programs), ["base", "head"], raw["config"]["rounds"]):
        sample = copy.deepcopy(samples[r, side])
        sample["program"] = name
        for op in [sample["check"], sample["build"], sample["first_run"], *sample["warm_runs"]]:
            stdout = b"" if op is sample["check"] or op is sample["build"] else programs[name].stdout
            op.update(stdout_b64=base64.b64encode(stdout).decode(), stdout_len=len(stdout),
                      stderr_b64="", stderr_len=0)
        raw["samples"].append(sample)
    identity = dict(workflow_sha=HARNESS, base_sha="a" * 40, head_sha="b" * 40, host="linux",
                    runner_os="Linux", runner_arch="X64", runner_name="test", hosted_image="unknown/unknown",
                    load_group="runtime", rounds=rounds, warm_runs=2, image=image, profile="release", rustc="test",
                    llvm="test", clang="test", kernel="Linux test 7.0", available_disk_kib=100000,
                    collected_at="2026-12-13T08:06:50Z")
    return {"identity.txt": "".join(f"{k}={v}\n" for k, v in identity.items()),
            "raw.json": raw, "summary.json": copy.deepcopy(summarize(raw)), "summary-error.txt": "",
            "report.md": "Historical human-readable report.\n"}


class BenchEvidenceTests(unittest.TestCase):
    def verify(self, files, *, digest=None, harness=HARNESS, repeat=None):
        with tempfile.TemporaryDirectory() as tmp:
            archive = Path(tmp) / "evidence.zip"
            with ZipFile(archive, "w") as bundle:
                for name, data in files.items():
                    bundle.writestr(name, json.dumps(data) if name.endswith(".json") else data)
                if repeat:
                    with warnings.catch_warnings():
                        warnings.simplefilter("ignore", UserWarning)
                        bundle.writestr(repeat, files[repeat])
            return verify_bundle(archive, digest or hashlib.sha256(archive.read_bytes()).hexdigest(), harness)

    def test_historical_classification_and_rendering_may_change(self):
        files = receipt()
        row = files["summary.json"]["programs"]["varint_loop"]["metrics"]["check_wall_ms"]
        row["status"] = "descriptive"  # Earlier report policy, same raw statistics.
        self.assertIsInstance(self.verify(files), dict)

    def test_exact_member_set_digest_and_workflow_identity(self):
        for key in ("missing", "extra", "duplicate", "digest", "workflow", "empty_report"):
            with self.subTest(key=key):
                files, options = receipt(), {}
                if key == "missing":
                    del files["summary-error.txt"]
                elif key == "extra":
                    files["extra/report.md"] = "duplicate report"
                elif key == "duplicate":
                    options["repeat"] = "identity.txt"
                elif key == "digest":
                    options["digest"] = "0" * 64
                elif key == "workflow":
                    options["harness"] = "1" * 40
                else:
                    files["report.md"] = ""
                with self.assertRaises(ValueError):
                    self.verify(files, **options)

    def test_arbitrary_rotation_is_not_the_workflow_order(self):
        files = receipt()
        raw = files["raw.json"]
        samples = {(s["round"], s["program"], s["side"]): s for s in raw["samples"]}
        order = schedule(sorted(raw["programs"]), ["base", "head"], 2)
        raw["samples"] = [samples[k] for k in order]
        with self.assertRaises(ValueError):
            self.verify(files)

    def test_workflow_bounds_and_summary_timestamp(self):
        with self.assertRaises(ValueError):
            self.verify(receipt(rounds=12))
        files = receipt()
        files["summary.json"]["collected_at"] = "2026-11-13T08:06:50+00:00"
        with self.assertRaises(ValueError):
            self.verify(files)

    def test_runner_and_image_must_match_recorded_execution_environment(self):
        for key in ("image", "runner"):
            files = receipt()
            raw = files["raw.json"]
            raw["host"][key] = "different"
            files["summary.json"] = summarize(raw)
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.verify(files)

    def test_statistics_revisions_and_oracles_are_independently_checked(self):
        for key in ("stats", "summary_identity", "identity_revision", "source", "oracle", "round", "output"):
            with self.subTest(key=key):
                files = receipt()
                raw, summary = files["raw.json"], files["summary.json"]
                if key == "stats":
                    summary["programs"]["rc_graph"]["metrics"]["run_wall_ms"]["base"]["max"] += 1
                elif key == "summary_identity":
                    summary["compilers"]["head"]["sha256"] = "d" * 64
                elif key == "identity_revision":
                    files["identity.txt"] = files["identity.txt"].replace("head_sha=" + "b" * 40, "head_sha=" + "c" * 40)
                elif key in ("source", "oracle"):
                    field = "source_sha256" if key == "source" else "expected_sha256"
                    raw["programs"]["rc_graph"][field] = "0" * 64
                    files["summary.json"] = summarize(raw)
                elif key == "round":
                    raw["samples"].pop()
                else:
                    op = raw["samples"][-1]["warm_runs"][-1]
                    op["stdout_b64"] = base64.b64encode(b"x" * op["stdout_len"]).decode()
                with self.assertRaises(ValueError):
                    self.verify(files)


if __name__ == "__main__":
    unittest.main()
