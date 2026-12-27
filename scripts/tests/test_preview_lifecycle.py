"""Run the checkout-free CI lifecycle with fixture tools, never a native build."""
import hashlib
import json
import shutil
import subprocess
import sys
import unittest

from scripts.tests import test_preview_install as fixtures


COMPILER = b'''#!/bin/sh
if [ "$1" = build ]; then
    while [ "$1" != -o ]; do shift; done
    cat > "$2" <<'END'
#!/bin/sh
for arg in "$@"; do echo "$arg"; done
echo processed
echo done
END
    chmod +x "$2"
elif [ "$1" = run ]; then
    while [ "$1" != -- ]; do shift; done
    shift
    for arg in "$@"; do echo "$arg"; done
    echo processed
    echo done
else
    exit 2
fi
'''


class PreviewLifecycleTests(unittest.TestCase):
    def exercise(self, *, prefer_path=False):
        fixture = fixtures.PreviewInstallProtocol()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        self.evidence = fixture.evidence
        self.evidence.mkdir()

        def prepare(files, manifest):
            files['bin/kovenc'] = COMPILER, 0o755
            manifest['files']['bin/kovenc'].update(
                sha256=hashlib.sha256(COMPILER).hexdigest(), size=len(COMPILER))

        driver = b'#!/bin/sh\n'
        if prefer_path:
            driver += b'if [ -x "${PATH%%:*}/kovenc" ]; then exec kovenc "$@"; fi\n'
        driver += b'exec "$(dirname "$0")/kovenc" "$@"\n'
        archive, checksum = fixture.dual_tool_package(driver=driver, prepare=prepare)
        for name in ('preview_manager.py', 'check_preview_install.py', 'check_preview_lifecycle.py'):
            shutil.copyfile(fixtures.ROOT / 'scripts' / name, fixture.root / name)
        return subprocess.run([sys.executable, '-B', 'check_preview_lifecycle.py',
                               '--archive', archive, '--sha256', checksum, '--evidence', self.evidence],
                              cwd=fixture.root, capture_output=True, timeout=30)

    def test_switch_back_to_single_tool_layout_keeps_the_same_program_usable(self):
        result = self.exercise()
        self.assertEqual(result.returncode, 0, result.stderr)
        for phase, commit in (('before', 'a' * 40), ('rollback', '0' * 40), ('after', None)):
            state = json.loads((self.evidence / f'managed.list.{phase}.json').read_bytes())
            self.assertEqual(state['current'], f'{commit}-aarch64-apple-darwin' if commit else None)
            self.assertEqual(len(state['versions']), int(commit is not None))
        for name in ('managed', 'managed.driver', 'managed.rollback'):
            self.assertEqual((self.evidence / f'{name}.stdout').read_bytes(),
                             'alpha\n你好\ntail\nprocessed\ndone\n'.encode())
            self.assertEqual((self.evidence / f'{name}.stderr').read_bytes(), b'')

    def test_driver_that_delegates_to_path_fails_even_when_it_passes_clean_install(self):
        result = self.exercise(prefer_path=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'foreign kovenc', result.stderr)
