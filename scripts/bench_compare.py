#!/usr/bin/env python3
"""Summarize one Koven sampler session, with descriptive same-job A/B flags."""

import argparse
import json
import math
from pathlib import Path
import re
from statistics import median

from bench_run import schedule


METRICS = (
    'check_wall_ms', 'build_wall_ms', 'build_cpu_ms', 'build_peak_rss_kib',
    'artifact_bytes', 'first_run_ms', 'run_wall_ms', 'run_peak_rss_kib',
)
# Relative to the base median. Absolute floors use the metric's native unit.
THRESHOLDS = {
    'check_wall_ms': (0.10, 30), 'build_wall_ms': (0.10, 30),
    'build_peak_rss_kib': (0.10, 16 * 1024), 'artifact_bytes': (0.02, 8 * 1024),
    'run_peak_rss_kib': (0.10, 4 * 1024),
}
MIN_ROUNDS = 10


def statistics(values):
    if not values:
        return None
    center = median(values)
    return dict(n=len(values), median=center, mad=median(abs(x - center) for x in values),
                min=min(values), max=max(values))


def noisy(metric, stats):
    if not stats:
        return False
    spread = stats['max'] - stats['min']
    if metric == 'artifact_bytes':
        return spread != 0
    # RSS has no time-valued floor. Keep RSS in KiB throughout.
    floor_mad, floor_range = (5, 10) if metric.endswith('_ms') else (0, 0)
    return (stats['mad'] > max(floor_mad, stats['median'] * 0.10) or
            spread > max(floor_range, stats['median'] * 0.20))


def collect_sample(sample, warm_count):
    """Extract successful invocations; a partially failed sample contributes nothing."""
    def measure(invocation, field):
        if invocation['ok'] is not True or invocation['exit_code'] != 0 or invocation['timed_out']:
            raise ValueError('successful sample contains failed invocation')
        value = invocation[field]
        if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
            raise ValueError(f'invalid {field}: {value}')
        return value

    runs = sample['warm_runs']
    if not isinstance(runs, list) or len(runs) != warm_count:
        raise ValueError('incomplete successful warm run set')
    size = sample['artifact_bytes']
    if type(size) is not int or size <= 0:
        raise ValueError('invalid artifact_bytes')
    build = sample['build']
    return {
        'check_wall_ms': [measure(sample['check'], 'wall_ms')],
        'build_wall_ms': [measure(build, 'wall_ms')],
        'build_cpu_ms': [measure(build, 'cpu_ms')],
        'build_peak_rss_kib': [measure(build, 'peak_rss_kib')],
        'artifact_bytes': [size],
        'first_run_ms': [measure(sample['first_run'], 'wall_ms')],
        'run_wall_ms': [measure(run, 'wall_ms') for run in runs],
        'run_peak_rss_kib': [measure(run, 'peak_rss_kib') for run in runs],
    }


def identity_text(fields, key):
    value = fields.get(key) if isinstance(fields, dict) else None
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f'missing or empty identity field {key}')
    return value


def require_hash(fields, key, length):
    if not re.fullmatch(rf'[0-9a-f]{{{length}}}', identity_text(fields, key)):
        raise ValueError(f'{key} must be a full {length}-digit lowercase hex digest')


def validate_session_identity(raw):
    host = raw['host']
    arch = identity_text(host, 'arch')
    if (identity_text(host, 'os') not in ('linux', 'macos') or arch.lower() == 'unknown' or
            not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_.-]*', arch)):
        raise ValueError('unsupported or unknown host identity')
    known = True
    build_settings = {}
    for compiler in raw['compilers'].values():
        require_hash(compiler, 'revision', 40)
        require_hash(compiler, 'sha256', 64)
        for key in ('profile', 'rustc', 'llvm'):
            value = identity_text(compiler, key).strip()
            if value.lower() == 'unknown':
                known = False
            elif key in build_settings and value != build_settings[key]:
                raise ValueError(f'different {key} values in the same A/B session')
            else:
                build_settings[key] = value
    for program in raw['programs'].values():
        for key in ('source_sha256', 'expected_sha256'):
            require_hash(program, key, 64)
    return known


def classify(metric, program, row, failed, rounds, known_toolchain, comparison):
    if failed:
        return 'failed'
    if 'base' not in row:
        return 'single'
    if rounds < MIN_ROUNDS:
        return 'insufficient'
    if not known_toolchain:
        return 'unknown_toolchain'
    if row['noisy_sides']:
        return 'noisy'
    threshold = THRESHOLDS.get(metric)
    if metric == 'run_wall_ms':
        threshold = (0.30 if program['tier'] == 1 else 0.10, 20)
    if not threshold or (metric.startswith('run_') and not program['runtime_aggregate']):
        return 'descriptive'
    base, head = row['base'], row['head']
    delta = row['delta']
    rel, absolute = threshold
    if abs(delta) <= max(absolute, rel * base['median'], head['mad'] + base['mad']):
        return 'within_threshold'
    if comparison == 'same_binary':
        return 'calibration_drift'
    return 'increase' if delta > 0 else 'decrease'


def summarize(raw):
    if raw['schema'] != 'koven-bench-raw/1' or raw['protocol'] != 'v1':
        raise ValueError('expected one koven-bench-raw/1 session with protocol v1')
    config = raw['config']
    rounds, warm_count = config['rounds'], config['warm_runs']
    if any(type(n) is not int or n < 1 for n in (rounds, warm_count)):
        raise ValueError('rounds and warm_runs must be positive integers')
    if not isinstance(raw['compilers'], dict):
        raise ValueError('missing compiler identities')
    sides = ['base', 'head'] if 'base' in raw['compilers'] else ['head']
    paired = len(sides) == 2
    if set(sides) != set(raw['compilers']) or config['order'] != ('AB/BA' if paired else 'single'):
        raise ValueError('compiler identities do not match sampling order')
    programs = raw['programs']
    if not isinstance(programs, dict) or not programs:
        raise ValueError('missing program identities')
    known_toolchain = validate_session_identity(raw)
    if paired and rounds % 2:
        raise ValueError('A/B requires balanced AB/BA rounds')
    samples = raw['samples']
    cycles_per_round = len(programs) * len(sides)
    if len(samples) != (rounds + 1) * cycles_per_round:
        raise ValueError('incomplete or duplicate sampling records')
    # Recover program order from warmup; JSON object key order is immaterial.
    names = list(dict.fromkeys(s['program'] for s in samples[:cycles_per_round]))
    if set(names) != set(programs):
        raise ValueError('warmup does not cover the declared program set')
    groups = {name: [] for name in names}
    for sample, expected in zip(samples, schedule(names, sides, rounds)):
        identity = (sample['round'], sample['program'], sample['side'])
        if type(sample['round']) is not int or identity != expected:
            raise ValueError(f'invalid sampling order: expected {expected}, got {identity}')
        groups[sample['program']].append(sample)
    result = {key: raw[key] for key in ('protocol', 'config', 'host', 'compilers')}
    for key in ('collected_at', 'started_at', 'completed_at'):
        if key in raw:
            result[key] = raw[key]
    comparison = 'single'
    if paired:
        binaries_match = raw['compilers']['base']['sha256'] == raw['compilers']['head']['sha256']
        comparison = 'same_binary' if binaries_match else 'different_binaries'
    result.update(schema='koven-bench-summary/1', comparison=comparison, programs={})
    for name, program in programs.items():
        if type(program['tier']) is not int or program['tier'] not in (1, 2):
            raise ValueError(f'{name}: unknown tier')
        if type(program['runtime_aggregate']) is not bool:
            raise ValueError(f'{name}: invalid runtime_aggregate')
        collected = {side: {m: [] for m in METRICS} for side in sides}
        failures = {side: 0 for side in sides}
        for sample in groups[name]:
            r, side = sample['round'], sample['side']
            if type(sample['ok']) is not bool:
                raise ValueError(f'{name}: invalid status')
            if not sample['ok']:
                failures[side] += 1
                continue
            values = collect_sample(sample, warm_count if r else 0)
            if r:
                for m, measurements in values.items():
                    collected[side][m].extend(measurements)
        metrics = {}
        for m in METRICS:
            row = {side: statistics(collected[side][m]) for side in sides}
            row['noisy_sides'] = [side for side in sides if noisy(m, row[side])]
            if paired and row['base'] and row['head']:
                row['delta'] = row['head']['median'] - row['base']['median']
            row['status'] = classify(m, program, row, any(failures.values()), rounds, known_toolchain, comparison)
            metrics[m] = row
        result['programs'][name] = dict(program, failures=failures, metrics=metrics)
    return result


STATUS = {'calibration_drift': 'A/A 校准超过调查线', 'increase': '增加，触发调查', 'decrease': '减少，触发调查',
          'within_threshold': '调查线以内', 'failed': '有失败，暂停判断',
          'noisy': '噪声超线，暂停判断', 'insufficient': '试采，轮数不足',
          'unknown_toolchain': '编译器构建信息未知，仅描述', 'descriptive': '仅描述', 'single': '单侧摘要'}


def markdown(summary):
    paired = 'base' in summary['compilers']
    sides = ['base', 'head'] if paired else ['head']
    host = summary['host']
    lines = ['# Koven 性能采样', '', f"宿主 {host['os']} / {host['arch']}。各值按指标名标出的单位计。",
             '每格依次列出中位数、MAD、最小值、最大值、有效样本数。调查线为候选值。', '']
    if summary['comparison'] == 'same_binary':
        lines.extend(['两侧使用同一二进制。差值用于 A/A 噪声校准。', ''])
    for side in sides:
        compiler = summary['compilers'][side]
        lines.append(f"- {side} `{compiler['revision']}`（{compiler['profile']}）")
    for name, program in summary['programs'].items():
        lines += ['', f'## {name}', '', '失败样本数 ' + '，'.join(
            f'{s} {program["failures"][s]}' for s in sides) + '。']
        if not program['runtime_aggregate']:
            lines.append('该程序的运行项仅供描述。')
        if program['tier'] == 1:
            lines.append('第一档运行时间包含进程启动。')
        headers = ['指标', *sides] + (['head − base'] if paired else []) + ['标记']
        lines += ['', '| ' + ' | '.join(headers) + ' |', '|' + '---|' * len(headers)]
        for m, row in program['metrics'].items():
            cells = [f'`{m}`']
            for s in sides:
                stats = row[s]
                cells.append(' / '.join(f'{stats[k]:g}' for k in ('median', 'mad', 'min', 'max', 'n'))
                             if stats else '—')
            if paired:
                cells.append(f'{row["delta"]:+g}' if 'delta' in row else '—')
            note = STATUS[row['status']]
            if row['noisy_sides']:
                note += '（' + ', '.join(row['noisy_sides']) + ' 超噪声线）'
            cells.append(note)
            lines.append('| ' + ' | '.join(cells) + ' |')
    return '\n'.join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('raw', type=Path)
    parser.add_argument('--json', action='store_true', help='print versioned summary JSON')
    args = parser.parse_args()
    try:
        result = summarize(json.loads(args.raw.read_text(encoding='utf-8')))
        print(json.dumps(result, indent=2, ensure_ascii=False, allow_nan=False) if args.json else markdown(result))
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.exit(2, f'Invalid benchmark session: {error}\n')


if __name__ == '__main__':
    main()
