#!/usr/bin/env python3
"""Preview local merged worktrees/branches and old /private/tmp/koven* Cargo caches."""
import argparse
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import time


def command(args, cwd=None):
    result = subprocess.run([str(a) for a in args], cwd=cwd, capture_output=True,
                            text=True, timeout=120)
    if result.returncode:
        raise RuntimeError(f'{args[0]} exited {result.returncode}: {result.stderr.strip()}')
    return result.stdout


def git(repo, *args):
    return command(['git', '-C', repo, *args])


def open_paths():
    """Fail closed if lsof cannot inspect this user's processes."""
    output = command(['lsof', '-nP', '-a', '-u', str(os.getuid()), '-Fn'])
    return [Path(line[1:]).resolve() for line in output.splitlines() if line.startswith('n/')]


def busy(path, opened):
    path = path.resolve()
    return any(p.resolve() == path or path in p.resolve().parents for p in opened)


def cache_snapshot(path):
    """Recognize output roots; reject links, mount crossings and source-root markers."""
    if path.is_symlink() or not path.is_dir():
        return None
    if not all((path / name).is_file() for name in ('.rustc_info.json', 'CACHEDIR.TAG')):
        return None
    if any((path / name).exists() for name in ('.git', 'Cargo.toml', 'src', 'crates')):
        return None
    stat = path.stat()
    newest, size = stat.st_mtime, 0
    def fail(error):
        raise error
    for root, dirs, files in os.walk(path, followlinks=False, onerror=fail):
        for name in dirs + files:
            item = Path(root) / name
            info = item.lstat()
            if (item.is_symlink() or info.st_dev != stat.st_dev
                    or name in ('.git', 'Cargo.toml', 'src', 'crates')
                    or item.suffix.lower() in ('.rs', '.ko', '.patch', '.diff')):
                return None
            newest = max(newest, info.st_mtime)
            size += info.st_blocks * 512
    return newest, size


def build_roots(tmp, cutoff, protected=()):
    found = []
    protected = [Path(p).resolve() for p in protected]
    for top in sorted(tmp.iterdir()):
        if not top.name.lower().startswith('koven') or top.is_symlink() or not top.is_dir():
            continue
        for root, dirs, files in os.walk(top, followlinks=False):
            path = Path(root)
            if (path.resolve() in protected
                    or any(p in path.resolve().parents for p in protected)
                    or (path / '.git').exists()):
                dirs[:] = []
                continue
            dirs[:] = sorted(d for d in dirs if d not in ('.git', 'node_modules')
                             and not (path / d).is_symlink())
            if '.rustc_info.json' not in files:
                continue
            dirs[:] = []
            snapshot = cache_snapshot(path)
            if snapshot and snapshot[0] < cutoff:
                found.append(path)
    return found


def remove_build(path, cutoff, opened, apply):
    snapshot = cache_snapshot(path)
    if not snapshot or snapshot[0] >= cutoff or busy(path, opened):
        return None
    if apply:
        shutil.rmtree(path)
    return {'kind': 'build', 'path': str(path), 'bytes': snapshot[1]}


def clean(path):
    # Ignored outputs may be valuable too: never force-remove a worktree containing them.
    return not git(path, 'status', '--porcelain', '--untracked-files=all', '--ignored').strip()


def worktrees(repo):
    # -z preserves spaces/newlines in paths; do not parse Git's quoted display paths.
    output = git(repo, 'worktree', 'list', '--porcelain', '-z')
    result = []
    for block in output.strip('\0').split('\0\0'):
        fields = dict(token.partition(' ')[::2] for token in block.split('\0') if token)
        result.append(fields)
    return result


def merged(repo, revision, base):
    result = subprocess.run(['git', '-C', str(repo), 'merge-base', '--is-ancestor', revision, base],
                            capture_output=True, text=True, timeout=30)
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr.strip())
    return result.returncode == 0


def cleanup(repo, cutoff, apply):
    """Use a fetched immutable main identity; never force-remove or reset anything."""
    git(repo, 'fetch', 'origin', 'main')
    base = git(repo, 'rev-parse', 'refs/remotes/origin/main').strip()
    opened = open_paths()
    report = {'apply': apply, 'base': base, 'cutoff': cutoff, 'actions': [], 'kept': []}
    def record(action):
        if action:
            report['actions'].append(action)
            print(json.dumps(action, ensure_ascii=False), flush=True)
    tmp = Path('/private/tmp')
    protected = [Path(w['worktree']) for w in worktrees(repo)]
    for path in build_roots(tmp, cutoff, protected):
        record(remove_build(path, cutoff, open_paths() if apply else opened, apply))
    primary = Path(git(repo, 'rev-parse', '--path-format=absolute', '--git-common-dir').strip()).parent
    planned_paths = set()
    for wt in worktrees(repo):
        path = Path(wt['worktree'])
        if path.resolve() in (repo, primary) or 'locked' in wt or not path.exists():
            continue
        if not merged(repo, wt['HEAD'], base):
            continue
        if busy(path, open_paths() if apply else opened) or not clean(path):
            report['kept'].append(str(path))
            continue
        if apply:
            # Recheck HEAD and let non-force Git enforce cleanliness/locks once more.
            if not merged(repo, git(path, 'rev-parse', 'HEAD').strip(), base):
                continue
            git(repo, 'worktree', 'remove', str(path))
        planned_paths.add(str(path))
        record({'kind': 'worktree', 'path': str(path)})
    checked = {w.get('branch') for w in worktrees(repo)
               if apply or w['worktree'] not in planned_paths}
    for branch in git(repo, 'for-each-ref', '--format=%(refname)', 'refs/heads').splitlines():
        if branch in checked or branch in ('refs/heads/main', 'refs/heads/master'):
            continue
        if merged(repo, branch, base):
            if apply:
                # -d can conservatively refuse even when origin/main contains this tip.
                git(repo, 'branch', '-d', '--', branch.removeprefix('refs/heads/'))
            record({'kind': 'branch', 'name': branch})
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apply', action='store_true', help='actually delete (default: preview)')
    parser.add_argument('--hours', type=float, default=3, help='minimum cache age, at least 3')
    args = parser.parse_args()
    if not math.isfinite(args.hours) or args.hours < 3:
        parser.error('--hours must be finite and >= 3')
    repo = Path(git(Path(__file__).resolve().parent, 'rev-parse', '--show-toplevel').strip()).resolve()
    try:
        report = cleanup(repo, time.time() - args.hours * 3600, args.apply)
        print(json.dumps(report, ensure_ascii=False, indent=2))
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f'cleanup stopped (earlier deletions are not rolled back): {error}\n')


if __name__ == '__main__':
    main()
