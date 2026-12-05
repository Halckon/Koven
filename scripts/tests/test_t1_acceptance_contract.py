import base64
import json
from pathlib import Path
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from conformance_runner import build_project_source
from t1_acceptance_contract import FIXTURES, EntryMode, RuntimeWitnessEvent, check_case_receipts, check_receipt

CONTRACT = json.loads((FIXTURES / "contract.json").read_text(encoding="utf-8"))


def runtime_events(resource_id, *kinds):
    return tuple(RuntimeWitnessEvent(kind, resource_id) for kind in kinds)


class T1AcceptanceContractTests(unittest.TestCase):

    def observe(self, case, *, mode=EntryMode.SINGLE, **overrides):
        expected = CONTRACT["cases"][case]
        receipt = {
            "returncode": 0,
            "stdout": b"",
            "stderr": b"",
            "timed_out": False,
            "witness": (),
        }
        receipt.update(overrides)
        return check_receipt(expected, FIXTURES / f"{case}.ko", mode, **receipt)

    def test_contract_is_planned_and_lists_each_source_once(self):
        self.assertEqual(CONTRACT["state"], "planned")
        self.assertEqual(set(CONTRACT["cases"]), {path.stem for path in FIXTURES.glob("*.ko")})
        self.assertEqual(len(CONTRACT["cases"]), 9)

    def test_explicit_join_rejects_duplicate_wait_and_drop(self):
        output = b"worker owns input\ndrop input\ncaller owns result\ndrop result\noutside\n"
        events = runtime_events(
            "worker-1",
            "worker_completion_held", "explicit_join_entered", "explicit_join_waiting",
            "worker_completion_released", "explicit_join_completed", "owner_scope_exited",
        )
        self.assertIsNone(self.observe("explicit_join", stdout=output, witness=events))
        self.assertIsNotNone(self.observe(
            "explicit_join", stdout=output, witness=(
                events[:-1] + runtime_events("worker-1", "implicit_join_entered", "implicit_join_completed") + events[-1:]
            ),
        ))
        self.assertIsNotNone(self.observe(
            "explicit_join", stdout=output.replace(b"drop result\n", b"drop result\n" * 2),
            witness=events,
        ))

    def test_implicit_join_requires_actual_wait_and_drop_before_scope_returns(self):
        output = b"worker returning\ndrop implicit result\noutside\n"
        events = runtime_events(
            "worker-1",
            "worker_completion_held", "implicit_join_entered", "implicit_join_waiting",
            "worker_completion_released", "implicit_join_completed", "owner_scope_exited",
        )
        self.assertIsNone(self.observe("implicit_join", stdout=output, witness=events))
        self.assertIsNotNone(self.observe("implicit_join", stdout=output, witness=events[:2] + events[3:]))
        self.assertIsNotNone(self.observe(
            "implicit_join", stdout=b"worker returning\noutside\ndrop implicit result\n",
            witness=events,
        ))
        self.assertIsNotNone(self.observe("implicit_join", stdout=output, witness=events, timed_out=True))

    def test_join_rejects_witness_labels_without_resource_identity(self):
        output = b"worker returning\ndrop implicit result\noutside\n"
        events = tuple(CONTRACT["cases"]["implicit_join"]["witness"])
        self.assertIsNotNone(self.observe("implicit_join", stdout=output, witness=events))

    def test_wait_cannot_be_satisfied_with_a_different_resource(self):
        for case, wrong_identity in (
            ("explicit_join", "worker-2"),
            ("implicit_join", "worker-2"),
            ("last_sender", "channel-2"),
        ):
            with self.subTest(case=case):
                expectation = CONTRACT["cases"][case]
                first, second, *remainder = runtime_events("observed", *expectation["witness"])
                events = (first, RuntimeWitnessEvent(second.kind, wrong_identity), *remainder)
                self.assertEqual(
                    self.observe(case, stdout=expectation["stdout"].encode(), witness=events),
                    "runtime witness mixes resource identities",
                )

    def test_closed_channel_drains_messages_before_reporting_empty(self):
        self.assertIsNone(self.observe("drain_cloned_senders", stdout=b"received a+b\nclosed and empty\n"))
        self.assertIsNotNone(self.observe(
            "drain_cloned_senders", returncode=-signal.SIGABRT,
            stderr=b"abort: expected both queued messages\n",
        ))

    def test_empty_channel_distinguishes_live_sender_from_end_of_stream(self):
        output = b"receiver observed null\n"
        events = runtime_events(
            "channel-1",
            "last_sender_release_held", "receiver_waiting_with_live_sender",
            "last_sender_release_released", "receive_returned_null",
        )
        self.assertIsNone(self.observe("last_sender", stdout=output, witness=events))
        self.assertIsNotNone(self.observe("last_sender", stdout=output, witness=events[:2] + events[2:][::-1]))

    def test_failed_send_consumes_payload_before_returning_once(self):
        self.assertIsNone(self.observe("closed_receiver", stdout=b"before send\ndrop rejected\nafter send\n"))
        for output in (
            b"before send\nafter send\n",
            b"before send\nafter send\ndrop rejected\n",
            b"before send\ndrop rejected\ndrop rejected\nafter send\n",
        ):
            with self.subTest(output=output):
                self.assertIsNotNone(self.observe("closed_receiver", stdout=output))

    def test_worker_abort_requires_real_signal_and_source_frame_in_both_modes(self):
        prefix = b"abort: T1 worker abort\n  at "
        for mode, frame in (
            (EntryMode.SINGLE, b"worker_abort.ko:3:9\n"),
            (EntryMode.PROJECT, b"src/app/main.ko:4:9\n"),
        ):
            with self.subTest(mode=mode):
                stderr = prefix + frame
                self.assertIsNone(self.observe(
                    "worker_abort", mode=mode, returncode=-signal.SIGABRT, stderr=stderr,
                    stdout=b"another thread could have written this\n",
                ))
                self.assertIsNotNone(self.observe("worker_abort", mode=mode, returncode=0, stderr=stderr))
                self.assertIsNotNone(self.observe("worker_abort", mode=mode, returncode=134, stderr=stderr))
                self.assertIsNotNone(self.observe(
                    "worker_abort", mode=mode, returncode=-signal.SIGABRT,
                    stderr=stderr.replace(b":9", b":10"),
                ))

    def test_public_transfer_rejections_require_the_intended_ownership_diagnostic(self):
        for case, diagnostic, span in (
            ("join_twice", "L0131", "7:13-7:19"),
            ("borrowed_capture", "L0138", "3:17-3:24"),
            ("rc_capture", "L0139", "3:39-6:6"),
        ):
            with self.subTest(case=case):
                header = f"error[{diagnostic}] {case}.ko:"
                stderr = f"{header}{span}: contract diagnostic\n".encode()
                other_span = f"{header}1:1-1:4: same diagnostic on another expression\n".encode()
                self.assertIsNone(self.observe(case, returncode=1, stderr=stderr))
                self.assertIsNotNone(self.observe(case, returncode=1, stderr=other_span))
                self.assertIsNotNone(self.observe(case, returncode=1, stderr=b"error[L0080]: unknown name\n"))
                self.assertIsNotNone(self.observe(case, returncode=1, stderr=stderr + b"error[L0080]: cascade\n"))
                self.assertIsNotNone(self.observe(case, returncode=0))

    def test_project_ownership_diagnostic_requires_transformed_source_coordinates(self):
        stderr = b"error[L0138] src/app/main.ko:4:17-4:24: contract diagnostic\n"
        self.assertIsNone(self.observe("borrowed_capture", mode=EntryMode.PROJECT, returncode=1, stderr=stderr))
        self.assertIsNotNone(self.observe(
            "borrowed_capture", mode=EntryMode.PROJECT, returncode=1,
            stderr=b"error[L0138] src/app/main.ko:3:17-3:24: contract diagnostic\n",
        ))


    def test_primary_diagnostic_must_be_unique_and_within_the_source(self):
        prefix = b"error[L0138] borrowed_capture.ko:"
        valid = prefix + b"3:17-3:24: contract diagnostic\n"
        for stderr in (
            valid + valid,
            valid.replace(b"borrowed_capture.ko", b"other.ko"),
            prefix + b"3:17-3:17: empty\n",
            prefix + b"3:24-3:17: reversed\n",
            prefix + b"3:17-300:1: outside fixture\n",
            prefix + b"3:17-3:310: outside line\n",
        ):
            with self.subTest(stderr=stderr):
                self.assertIsNotNone(self.observe("borrowed_capture", returncode=1, stderr=stderr))

    def last_sender_receipt(self):
        case = "last_sender"
        _, transform = build_project_source((FIXTURES / f"{case}.ko").read_bytes())
        expected = CONTRACT["cases"][case]
        modes = {
            mode: {
                "source_sha256": transform[digest],
                "exit": 0,
                "timed_out": False,
                "stdout_b64": base64.b64encode(expected["stdout"].encode()).decode("ascii"),
                "stderr_b64": "",
                "witness": [{"kind": kind, "resource_id": "observed"} for kind in expected["witness"]],
            }
            for mode, digest in (
                ("single", "original_source_sha256"), ("project", "transformed_source_sha256"),
            )
        }
        return {"case": case, "project_transform": transform, "modes": modes}

    def test_case_receipt_requires_distinct_source_layouts(self):
        receipt = self.last_sender_receipt()
        self.assertIsNone(check_case_receipts(receipt))
        receipt["modes"]["project"] = receipt["modes"]["single"]
        self.assertEqual(check_case_receipts(receipt), "project: source digest does not match this entry")
        del receipt["modes"]["project"]
        self.assertEqual(check_case_receipts(receipt), "expected exactly the single and project observations")

    def test_case_receipt_binds_observations_to_the_fixture_and_project_transform(self):
        receipt = self.last_sender_receipt()
        receipt["case"] = "closed_receiver"
        self.assertEqual(check_case_receipts(receipt), "project transform does not match the fixture")
        receipt = self.last_sender_receipt()
        receipt["project_transform"]["project_toml_sha256"] = "0" * 64
        self.assertEqual(check_case_receipts(receipt), "project transform does not match the fixture")

    def test_case_receipt_rejects_missing_or_malformed_raw_observations(self):
        for change in (
            {"exit": False}, {"timed_out": 0}, {"stderr_b64": "$"},
            {"witness": "not a list"}, {"witness": [{"kind": "missing ID"}]},
        ):
            with self.subTest(change=change):
                receipt = self.last_sender_receipt()
                receipt["modes"]["project"].update(change)
                self.assertIsNotNone(check_case_receipts(receipt))
        receipt = self.last_sender_receipt()
        del receipt["modes"]["project"]["exit"]
        self.assertIsNotNone(check_case_receipts(receipt))

    def test_receipt_cli_checks_observations_without_running_the_compiler(self):
        command = [sys.executable, str(FIXTURES.parents[2] / "t1_acceptance_contract.py")]
        with TemporaryDirectory() as temp:
            path = Path(temp) / "receipt.json"
            receipt = self.last_sender_receipt()
            path.write_text(json.dumps(receipt), encoding="utf-8")
            result = subprocess.run([*command, str(path)], capture_output=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(b"planned observations for last_sender", result.stdout)
            receipt["modes"]["project"]["timed_out"] = True
            path.write_text(json.dumps(receipt), encoding="utf-8")
            result = subprocess.run([*command, str(path)], capture_output=True, check=False)
            self.assertEqual(result.returncode, 1)
            self.assertIn(b"project: watchdog expired", result.stderr)


    def test_receipt_cli_rejects_duplicate_observations_and_fields(self):
        command = [sys.executable, str(FIXTURES.parents[2] / "t1_acceptance_contract.py")]
        with TemporaryDirectory() as temp:
            path = Path(temp) / "receipt.json"
            receipt = self.last_sender_receipt()
            valid = json.dumps(receipt)
            self.assertIn('"modes":', valid)
            self.assertIn('"exit": 0', valid)
            conflicting = [
                valid.replace('"modes":', '"modes": {}, "modes":', 1),
                valid.replace('"exit": 0', '"exit": 1, "exit": 0', 1),
            ]
            for document, key in zip(conflicting, ("modes", "exit"), strict=True):
                with self.subTest(key=key):
                    path.write_text(document, encoding="utf-8")
                    result = subprocess.run([*command, str(path)], capture_output=True, check=False)
                    self.assertEqual(result.returncode, 1)
                    self.assertEqual(result.stdout, b"")
                    self.assertIn(f"duplicate JSON key: {key}".encode(), result.stderr)


if __name__ == "__main__":
    unittest.main()
