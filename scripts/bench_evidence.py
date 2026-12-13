#!/usr/bin/env python3
"""Retain or independently check a Koven Performance A/B Actions ZIP."""

import argparse
import base64
import json
from pathlib import Path
import re
import tempfile
import zipfile

from bench_compare import summarize
from bench_run import ROOT, load_programs
from check_release_actions import (
    gh_api, integer_id, publish_release_directory, successful_job, verify_artifact_record,
)
from check_release_evidence import object_from
from check_preview_install import sha256

FILES = {'identity.txt', 'raw.json', 'summary.json', 'summary-error.txt', 'report.md'}
ARCH = {'linux': 'x86_64', 'macos': 'arm64'}
RUNTIME = ['varint_loop', 'map_wordfreq', 'rc_graph']
# The workflow caps rounds at 10 and warm launches at 20 for a fixed corpus.
MAX_BYTES = 64 * 1024 * 1024


def check_output(invocation, stdout, stderr):
    if not invocation['ok'] or invocation['exit_code'] != 0 or invocation['timed_out']:
        raise ValueError('failed invocation in successful job')
    for stream, expected in [('stdout', stdout), ('stderr', stderr)]:
        if (invocation[stream + '_len'] != len(expected) or
                invocation[stream + '_b64'] != base64.b64encode(expected).decode('ascii')):
            raise ValueError(f'incorrect {stream} bytes')


def verify_session(identity, raw, summary, harness):
    host, group = identity['host'], identity['load_group']
    config = raw['config']
    if (not re.fullmatch('[0-9a-f]{40}', harness) or identity['workflow_sha'] != harness
            or host not in ARCH or group not in ('runtime', 'conformance')
            or raw['host']['os'] != host or raw['host']['arch'] != ARCH[host]
            or raw['host']['ci'] is not True or config['order'] != 'AB/BA'
            or not 2 <= config['rounds'] <= 10 or not 1 <= config['warm_runs'] <= 20
            or any(int(identity[k]) != config[k] for k in ('rounds', 'warm_runs'))):
        raise ValueError('workflow or host identity mismatch')
    runner = f"{identity['runner_name']} ({identity['runner_os']}/{identity['runner_arch']})"
    image = identity['image'] + ('/' + identity['hosted_image'] if host == 'macos' else '')
    if raw['host']['runner'] != runner or raw['host']['image'] != image:
        raise ValueError('runner or image identity mismatch')
    compilers = raw['compilers']
    for side in ('base', 'head'):
        compiler = compilers[side]
        if (compiler['revision'] != identity[side + '_sha'] or compiler['profile'] != 'release'
                or any(compiler[k] != identity[k] for k in ('profile', 'rustc', 'llvm'))):
            raise ValueError('compiler identity mismatch')
    if identity['base_sha'] == identity['head_sha'] and compilers['base']['sha256'] != compilers['head']['sha256']:
        raise ValueError('A/A did not reuse the same compiler')

    programs = load_programs(ROOT, RUNTIME if group == 'runtime' else [])
    if raw['programs'] != {name: p.identity for name, p in programs.items()}:
        raise ValueError('corpus or oracle differs from checkout')
    # summarize checks rotation from warmup, but local runs may choose any initial order.
    initial = [s['program'] for s in raw['samples'] if s['round'] == 0 and s['side'] == 'base']
    if initial != list(programs):
        raise ValueError('warmup order differs from the workflow')
    computed = summarize(raw)
    for cycle in raw['samples']:
        if not cycle['ok']:
            raise ValueError('failed cycle in successful job')
        program = programs[cycle['program']]
        for key in ('check', 'build'):
            check_output(cycle[key], b'', b'')
        for launch in [cycle['first_run'], *cycle['warm_runs']]:
            check_output(launch, program.stdout, program.stderr)

    # The investigation rules can evolve. Verify the measurements independently
    # without rewriting historical classifications or the original Markdown.
    for key in ('schema', 'protocol', 'config', 'host', 'compilers', 'comparison', 'collected_at'):
        if computed[key] != summary[key]:
            raise ValueError(f'summary identity mismatch: {key}')
    if computed['programs'].keys() != summary['programs'].keys():
        raise ValueError('summary program mismatch')
    for name, expected in computed['programs'].items():
        saved = summary['programs'][name]
        if any(saved[k] != v for k, v in expected.items() if k != 'metrics'):
            raise ValueError(f'{name}: summary input mismatch')
        if saved['metrics'].keys() != expected['metrics'].keys():
            raise ValueError(f'{name}: summary metric mismatch')
        for metric, row in expected['metrics'].items():
            if any(row[k] != saved['metrics'][metric][k] for k in ('base', 'head', 'delta')):
                raise ValueError(f'{name}: {metric} statistics mismatch')
    return dict(host=host, group=group, harness=harness, base=identity['base_sha'],
                head=identity['head_sha'], comparison=computed['comparison'], cycles=len(raw['samples']))


def verify_bundle(archive, digest, harness):
    """Read only the five expected members, never extracting or executing ZIP contents."""
    if archive.stat().st_size > MAX_BYTES or sha256(archive) != digest:
        raise ValueError('archive size or SHA-256 mismatch')
    try:
        with zipfile.ZipFile(archive) as bundle:
            members = bundle.infolist()
            if (len(members) != len(FILES) or {m.orig_filename for m in members} != FILES
                    or sum(m.file_size for m in members) > MAX_BYTES):
                raise ValueError('unexpected benchmark ZIP members or size')
            if bundle.read('summary-error.txt') or not bundle.read('report.md').strip():
                raise ValueError('missing or failed benchmark report')
            identity = {}
            for line in bundle.read('identity.txt').decode().splitlines():
                key, value = line.split('=', 1)
                if key in identity:
                    raise ValueError(f'duplicate identity: {key}')
                identity[key] = value
            raw = object_from(bundle.read('raw.json'), 'raw')
            summary = object_from(bundle.read('summary.json'), 'summary')
        return verify_session(identity, raw, summary, harness)
    except (KeyError, TypeError, AttributeError, RuntimeError, zipfile.BadZipFile) as exc:
        raise ValueError(f'invalid benchmark archive: {exc}') from exc


def capture(run_id, attempt, harness, host, destination):
    """Stage one fixed attempt next to its destination, then publish exclusively."""
    if destination.exists():
        raise FileExistsError(destination)
    if not integer_id(run_id) or not integer_id(attempt) or host not in ARCH:
        raise ValueError('invalid run, attempt or host')
    prefix = 'repos/Halckon/Koven/actions'
    endpoint = f'{prefix}/runs/{run_id}/attempts/{attempt}'
    run = object_from(gh_api(endpoint), 'run')
    repo = run['repository']
    if (run['id'] != run_id or run['run_attempt'] != attempt or run['head_sha'] != harness
            or run['path'] != '.github/workflows/bench.yml' or run['event'] != 'workflow_dispatch'
            or run['status'] != 'completed' or run['conclusion'] != 'success'
            or repo['full_name'].lower() != 'halckon/koven' or not integer_id(repo['id'])):
        raise ValueError('expected a successful Koven bench workflow at the pinned revision')
    jobs = object_from(gh_api(endpoint + '/jobs'), 'jobs')
    if jobs['total_count'] != 1 or len(jobs['jobs']) != 1:
        raise ValueError('expected one benchmark job')
    job = successful_job(jobs['jobs'], f'Same-host performance A/B ({host})', run_id, attempt, harness)
    name = f'performance-ab-{host}-{run_id}-{attempt}'
    records = object_from(gh_api(f'{prefix}/runs/{run_id}/artifacts?name={name}'), 'artifacts')
    if records['total_count'] != 1 or len(records['artifacts']) != 1:
        raise ValueError('expected one benchmark artifact for this attempt')
    item = records['artifacts'][0]
    digest = item['digest'].removeprefix('sha256:')
    if not integer_id(item['id']) or item['size_in_bytes'] > MAX_BYTES or not re.fullmatch('[0-9a-f]{64}', digest):
        raise ValueError('invalid artifact metadata')
    verify_artifact_record(item, item['id'], name, digest, repo['id'], run_id, harness)

    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        stage = Path(tmp) / 'bundle'
        stage.mkdir()
        archive = stage / 'evidence.zip'
        with archive.open('xb') as stream:
            gh_api(f"{prefix}/artifacts/{item['id']}/zip", '--allow-escape-sequences', stdout=stream)
        if archive.stat().st_size != item['size_in_bytes'] or sha256(archive) != digest:
            raise ValueError('downloaded ZIP differs from GitHub artifact')
        result = verify_bundle(archive, digest, harness)
        if result['host'] != host:
            raise ValueError('archive host differs from job')
        result.update(run_id=run_id, attempt=attempt, job_id=job['id'], artifact_id=item['id'],
                      artifact_digest=item['digest'], expires_at=item['expires_at'])
        (stage / 'receipt.json').write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')
        publish_release_directory(stage, destination)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    save = commands.add_parser('capture')
    save.add_argument('--run', required=True, type=int)
    save.add_argument('--attempt', required=True, type=int)
    save.add_argument('--host', required=True, choices=ARCH)
    save.add_argument('--output', required=True, type=Path)
    check = commands.add_parser('verify')
    check.add_argument('archive', type=Path)
    check.add_argument('--sha256', required=True)
    for command in (save, check):
        command.add_argument('--harness', required=True)
    args = parser.parse_args()
    try:
        if args.command == 'capture':
            result = capture(args.run, args.attempt, args.harness, args.host, args.output)
        else:
            result = verify_bundle(args.archive, args.sha256, args.harness)
        print(json.dumps(result, indent=2))
    except (OSError, ValueError, KeyError, AttributeError, TypeError) as exc:
        parser.exit(2, f'bench_evidence: {exc}\n')


if __name__ == '__main__':
    main()
