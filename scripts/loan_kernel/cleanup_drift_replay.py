"""重放公共合流的条件析构主例，用提前返回正控的逐字节输出验证两种写法。

    python3 -m scripts.loan_kernel.cleanup_drift_replay --compiler /path/to/kovenc

正控通过时，已知阻塞 KNOWN_DEFERRED 与原生次序恢复 RECOVERED 均退出 0。
其余观测为 FAILED。JSON 中的 stdout/stderr 为 UTF-8 文本，非 UTF-8 流用 base64 对象保存。
"""

import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from .kernel_differential import CORPUS, sha256


ORIGINAL = 'cleanup-conditional-after-join.ko'
CONTROL = 'cleanup-conditional-early-return-control.ko'
DEFERRED = {
    'check': 'error: check failed: ownership analysis contains deferred codegen facts\n',
    'run': 'error: native build failed: ownership analysis contains deferred codegen facts\n',
}


def stream(raw):
    try:
        return raw.decode('utf-8')
    except UnicodeDecodeError:
        return {'base64': base64.b64encode(raw).decode('ascii')}


def invoke(compiler, source, command):
    try:
        proc = subprocess.run([compiler, command, source.name], cwd=source.parent,
                              capture_output=True, timeout=30)
    except subprocess.TimeoutExpired as error:
        return {'returncode': None, 'error': 'TIMEOUT', 'stdout': stream(error.stdout or b''),
                'stderr': stream(error.stderr or b'')}
    except OSError as error:
        return {'returncode': None, 'error': str(error), 'stdout': '', 'stderr': ''}
    return {'returncode': proc.returncode, 'stdout': stream(proc.stdout), 'stderr': stream(proc.stderr)}


def observe(compiler, name, contents, command):
    with tempfile.TemporaryDirectory() as directory:
        source = Path(directory) / name
        source.write_bytes(contents)
        result = invoke(compiler, source, command)
        try:
            unchanged = source.is_file() and not source.is_symlink() and source.read_bytes() == contents
        except OSError:
            unchanged = False
        if not unchanged:
            result['input_changed'] = True
        return result


def replay(compiler):
    if not compiler.is_file():
        raise OSError('compiler must be a regular file')
    golden = (CORPUS / CONTROL).with_suffix('.stdout').read_bytes()
    expected = {'check': {'returncode': 0, 'stdout': '', 'stderr': ''},
                'run': {'returncode': 0, 'stdout': stream(golden), 'stderr': ''}}
    deferred = {command: {'returncode': 2, 'stdout': '', 'stderr': message}
                for command, message in DEFERRED.items()}
    report = {'compiler_sha256': sha256(compiler), 'golden_sha256': hashlib.sha256(golden).hexdigest(), 'cases': {}}
    for name in (ORIGINAL, CONTROL):
        contents = (CORPUS / name).read_bytes()
        observations = {command: observe(compiler, name, contents, command) for command in ('check', 'run')}
        if observations == expected:
            verdict = 'MATCHED'
        elif name == ORIGINAL and observations == deferred:
            verdict = 'KNOWN_DEFERRED'
        else:
            verdict = 'FAILED'
        report['cases'][name] = {'source_sha256': hashlib.sha256(contents).hexdigest(),
                                 'status': verdict, **observations}
    # 本地构建可能在重放期间替换 kovenc，四次观测必须能归到同一工件。
    try:
        final_digest = sha256(compiler) if compiler.is_file() else None
    except OSError:
        final_digest = None
    if final_digest != report['compiler_sha256']:
        report.update(status='FAILED', final_compiler_sha256=final_digest)
        return report
    original = report['cases'][ORIGINAL]['status']
    if report['cases'][CONTROL]['status'] == 'MATCHED' and original == 'MATCHED':
        report['status'] = 'RECOVERED'
    elif report['cases'][CONTROL]['status'] == 'MATCHED' and original == 'KNOWN_DEFERRED':
        report['status'] = 'KNOWN_DEFERRED'
    else:
        report['status'] = 'FAILED'
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--compiler', type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        report = replay(args.compiler.resolve(strict=True))
    except OSError as error:
        print(json.dumps({'status': 'FAILED', 'error': str(error)}))
        return 2
    print(json.dumps(report, indent=2))
    return int(report['status'] == 'FAILED')


if __name__ == '__main__':
    sys.exit(main())
