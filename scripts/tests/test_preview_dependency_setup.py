"""Shared setup must refresh the runtime closure, not inherit runner image drift."""
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class PreviewDependencySetup(unittest.TestCase):
    def test_candidate_bootstrap_rejects_ubuntu_26_before_dispatch(self):
        scripts = ROOT / 'scripts'
        with tempfile.TemporaryDirectory() as temp:
            tools = Path(temp)
            for name in ('install_preview_dependencies.sh', 'install_ci_llvm.sh'):
                shutil.copyfile(scripts / name, tools / name)
            bash_env = tools / 'host.bash'
            bash_env.write_text(
                'uname() { case "$1" in -s) echo Linux ;; -m) echo x86_64 ;; esac; }\n'
                'source() { ID=ubuntu; VERSION_ID=26.04; }\n'
                'sudo() { echo "unexpected sudo" >&2; return 99; }\n'
            )
            result = subprocess.run(
                ['bash', str(tools / 'install_preview_dependencies.sh')],
                env={**os.environ, 'BASH_ENV': str(bash_env)},
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(result.returncode, 1)
            self.assertEqual(result.stdout, '')
            self.assertEqual(
                result.stderr,
                'This candidate supports measured macOS arm64 and Ubuntu 24.04 x86_64 hosts only.\n',
            )

    def test_llvm_install_explicitly_refreshes_existing_lzma_runtime(self):
        source = (ROOT / 'scripts/install_ci_llvm.sh').read_text().replace('\\\n', ' ')
        commands = [shlex.split(line) for line in source.splitlines()
                    if line.startswith('sudo apt-get ')]
        installs = [command for command in commands if 'install' in command]
        self.assertEqual(len(installs), 1)
        self.assertIn('liblzma5:amd64=$lzma_version', installs[0],
                      'LLVM dependency satisfaction alone retains different preinstalled liblzma builds')
        self.assertNotIn('--allow-unauthenticated', installs[0])

    def test_only_linux_preview_jobs_opt_into_glibc_sync(self):
        workflow = (ROOT / '.github/workflows/ci.yml').read_text()
        jobs = dict(section.split(':', 1) for section in re.split(r'\n  (?=\S)', workflow))
        opt_in = "\n    env:\n      KOVEN_PREVIEW_CI_SYNC_GLIBC: '1'\n"
        self.assertEqual(workflow.count('KOVEN_PREVIEW_CI_SYNC_GLIBC'), 2)
        for job in ('preview-linux-produce', 'preview-linux-consume'):
            self.assertIn(opt_in, jobs[job])

    def test_producer_and_consumer_share_the_same_setup(self):
        producer = (ROOT / '.github/actions/setup-llvm/action.yml').read_text()
        consumer = (ROOT / 'scripts/install_preview_dependencies.sh').read_text()
        self.assertIn('bash scripts/install_ci_llvm.sh', producer)
        self.assertIn('bash "$script_directory/install_ci_llvm.sh"', consumer)
        self.assertIn('/opt/homebrew/bin/brew update', producer)
        self.assertIn('/opt/homebrew/bin/brew update', consumer)
        self.assertIn('/opt/homebrew/bin/brew upgrade zstd', producer)
        self.assertIn('/opt/homebrew/bin/brew upgrade zstd', consumer)
        self.assertLess(producer.index('/opt/homebrew/bin/brew update'),
                        producer.index('/opt/homebrew/bin/brew upgrade zstd'))
        self.assertLess(consumer.index('/opt/homebrew/bin/brew update'),
                        consumer.index('/opt/homebrew/bin/brew upgrade zstd'))


if __name__ == '__main__':
    unittest.main()
