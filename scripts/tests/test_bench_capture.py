"""Only publish an intact artifact from the requested successful bench attempt."""

from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import bench_evidence as evidence


class CaptureTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dest = Path(tmp.name) / 'saved'
        self.sha = 'a' * 40
        self.data = b'fake archive'
        self.run = dict(id=42, run_attempt=2, head_sha=self.sha, status='completed', conclusion='success',
                        path='.github/workflows/bench.yml', event='workflow_dispatch',
                        repository=dict(id=10, full_name='Halckon/Koven'))
        self.job = dict(id=100, run_attempt=2, run_id=42, name='Same-host performance A/B (linux)',
                        head_sha=self.sha, status='completed', conclusion='success')
        self.artifact = dict(id=5, name='performance-ab-linux-42-2', digest='sha256:' + sha256(self.data).hexdigest(),
                             size_in_bytes=len(self.data), expired=False, expires_at='2026-12-16T00:00:00Z',
                             workflow_run=dict(repository_id=10, id=42, head_sha=self.sha))

    def get(self, path, *options, **kwargs):
        prefix = 'repos/Halckon/Koven/actions/'
        self.assertTrue(path.startswith(prefix))
        if path.endswith('/zip'):
            self.assertEqual(path, prefix + 'artifacts/5/zip')
            kwargs['stdout'].write(self.data)
            return
        return json.dumps({
            'runs/42/attempts/2': self.run,
            'runs/42/attempts/2/jobs': dict(total_count=1, jobs=[self.job]),
            'runs/42/artifacts?name=performance-ab-linux-42-2': dict(total_count=1, artifacts=[self.artifact]),
        }[path[len(prefix):]]).encode()

    def capture(self):
        with patch.object(evidence, 'gh_api', side_effect=self.get), patch.object(
                evidence, 'verify_bundle', return_value={'host': 'linux', 'group': 'runtime'}):
            return evidence.capture(42, 2, self.sha, 'linux', self.dest)

    def test_wrong_source_attempt_or_bytes_do_not_publish(self):
        for obj, field, value in [(self.run, 'path', '.github/workflows/ci.yml'),
                                  (self.run, 'event', 'pull_request'), (self.run, 'conclusion', 'failure'),
                                  (self.run, 'head_sha', 'b'*40), (self.job, 'run_attempt', 1),
                                  (self.artifact, 'expired', True), (self.artifact, 'size_in_bytes', 2),
                                  (self.artifact, 'digest', 'sha256:' + '0'*64),
                                  (self.artifact['workflow_run'], 'id', 41)]:
            with self.subTest(field=field), patch.dict(obj, {field: value}):
                with self.assertRaises(ValueError):
                    self.capture()
                self.assertEqual(list(self.dest.parent.iterdir()), [])

    def test_receipt_and_zip_are_published_together_without_replacement(self):
        self.capture()
        self.assertEqual((self.dest / 'evidence.zip').read_bytes(), self.data)
        receipt = json.loads((self.dest / 'receipt.json').read_bytes())
        self.assertEqual(receipt['artifact_digest'], self.artifact['digest'])
        self.assertEqual(receipt['attempt'], 2)
        with self.assertRaises(FileExistsError):
            self.capture()
        self.assertEqual((self.dest / 'evidence.zip').read_bytes(), self.data)
