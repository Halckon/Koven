"""Ordinary metadata fixtures for conservative PR code-CI reuse."""
import copy
import importlib.util
import io
import itertools
import json
from pathlib import Path
import unittest
import sys
from unittest.mock import patch
from contextlib import redirect_stdout
import os
import re
import subprocess
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
SPEC = importlib.util.spec_from_file_location('pr_ci_reuse', Path(__file__).resolve().parents[1] / 'pr_ci_reuse.py')
CI = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CI)

DUAL = dict(rust='true', preview='true', editors='true', macos='true', host_policy_version='3')
DYNAMIC_OS = 'os: ${{ fromJSON(needs.changes.outputs.macos == \'true\' && \'["ubuntu-26.04","macos-15"]\' || \'["ubuntu-26.04"]\') }}'


def workflow_job_names(flags):
    """Read the real job names/matrices, independently of the reuse allowlist."""
    workflow = (Path(__file__).resolve().parents[2] / CI.WORKFLOW).read_text()
    job_ids = []
    if flags['rust'] == 'true' or flags['preview'] == 'true':
        job_ids += ['fmt', 'clippy', 'test', 'test-d10', 'test-e2']
        if flags['macos'] == 'true':
            job_ids += ['test-macos-d10-e2']
    if flags['preview'] == 'true':
        job_ids += ['preview-linux-produce', 'preview-linux-consume']
        if flags['macos'] == 'true':
            job_ids += ['preview-macos-produce', 'preview-macos-consume']
    if flags['editors'] == 'true':
        job_ids += ['editors']
    names = set()
    for job_id in job_ids:
        body = re.search(r'^  ' + re.escape(job_id) + r':\n(.*?)(?=^  [a-z][a-z0-9-]*:\n|\Z)',
                         workflow, re.M | re.S).group(1)
        name = re.search(r'^    name: (.+)$', body, re.M).group(1)
        if '${{ matrix.os }}' in name:
            if job_id in ('clippy', 'test') and DYNAMIC_OS in body:
                hosts = ['ubuntu-26.04', 'macos-15'] if flags['macos'] == 'true' else ['ubuntu-26.04']
            elif job_id in ('test-d10', 'test-e2') and 'os: [ubuntu-26.04]' in body:
                hosts = ['ubuntu-26.04']
            else:
                raise AssertionError(f'unrecognized physical matrix for {job_id}')
            expanded = [name.replace('${{ matrix.os }}', host.strip()) for host in hosts]
        else:
            expanded = [name]
        for actual in expanded:
            if '${{' in actual or actual in names:
                raise AssertionError(f'unsupported or duplicate workflow job name: {actual}')
            names.add(actual)
    return names


class ReuseTests(unittest.TestCase):
    def setUp(self):
        self.context = dict(repository='owner/repo', head_repository='owner/fork',
                            number=7, base='b' * 40, head='c' * 40,
                            merge='e' * 40, fingerprint='d' * 64, workflow_id=9, run_id=20)
        self.flags = DUAL.copy()
        self.run = dict(id=10, workflow_id=9, display_title='CI pull_request PR 7', event='pull_request', status='completed',
                        conclusion='success', run_attempt=1, head_sha='a' * 40,
                        repository={'full_name': 'owner/repo'},
                        head_repository={'full_name': 'owner/fork'},
                        pull_requests=[{'number': 7}], path='.github/workflows/ci.yml')
        self.jobs = [dict(name=name, status='completed', conclusion='success', run_id=10)
                     for name in workflow_job_names(self.flags) | {CI.marker_name({**self.context, 'head': 'a' * 40}, self.flags)}]

    def valid(self):
        return CI.valid_evidence(self.run, self.jobs, self.context, self.flags,
                                 lambda head, merge, base, flags: 'd' * 64)

    def test_marker_cannot_downgrade_host_or_policy(self):
        marker = next(job for job in self.jobs if job['name'].startswith('Code CI Evidence'))
        original = marker['name']
        for invalid in (original.replace('v2', 'v1').split(' p3-')[0],
                        original.replace('p3-dual', 'p3-linux'), original.replace('p3-', 'p1-')):
            marker['name'] = invalid
            self.assertFalse(self.valid())
        marker['name'] = original
        self.flags['host_policy_version'] = '1'
        self.assertFalse(self.valid())

    def test_linux_reuse_requires_every_linux_job_and_never_proves_dual(self):
        self.flags['macos'] = 'false'
        self.jobs = [job for job in self.jobs if '(macos-' not in job['name']]
        self.assertFalse(self.valid())
        for job in self.jobs:
            job['name'] = job['name'].replace('p3-dual', 'p3-linux')
        self.assertTrue(self.valid())
        self.flags['macos'] = 'true'
        self.assertFalse(self.valid())
        self.flags['macos'] = 'false'
        self.jobs = [job for job in self.jobs if not job['name'].startswith('Targeted Tests E2')]
        self.assertFalse(self.valid())

    def test_contract_is_bound_to_fingerprint(self):
        with patch.object(CI, 'tree_inputs', return_value=b'tree'):
            baseline = CI.input_fingerprint('head', 'merge', 'base', self.flags)
            for flag in ('macos', 'preview', 'editors'):
                self.assertNotEqual(baseline, CI.input_fingerprint(
                    'head', 'merge', 'base', {**self.flags, flag: 'false'}))
            with self.assertRaises(CI.ReuseUnavailable):
                CI.input_fingerprint('head', 'merge', 'base', dict(DUAL, host_policy_version='0'))

    def test_successful_same_inputs(self):
        self.assertTrue(self.valid())

    def test_empty_pr_array_uses_immutable_event_derived_run_name(self):
        self.run['pull_requests'] = []
        self.assertTrue(self.valid())
        self.run.pop('display_title')
        self.assertFalse(self.valid())

    def test_pr_identity_cannot_be_replaced_by_free_title_or_conflicting_metadata(self):
        for title in ('Update README', 'CI pull_request PR 8', 'prefix CI pull_request PR 7'):
            self.run['display_title'] = title
            self.assertFalse(self.valid())
        self.run['display_title'] = 'CI pull_request PR 7'
        self.run['pull_requests'] = [{'number': 8}]
        self.assertFalse(self.valid())
        self.run['pull_requests'] = []
        for job in self.jobs:
            if job['name'].startswith('Code CI Evidence'):
                job['name'] = job['name'].replace('PR7 ', 'PR8 ')
        self.assertFalse(self.valid())

    def test_api_workflow_path_may_include_documented_ref_suffix(self):
        self.run['path'] += '@refs/pull/7/merge'
        self.assertTrue(self.valid())

    def test_context_uses_actual_merge_base_when_event_base_is_stale(self):
        env = dict(GITHUB_REPOSITORY='owner/repo', GITHUB_SHA='e' * 40,
                   GITHUB_RUN_ID='20', GITHUB_REF='refs/pull/7/merge')
        event = {'pull_request': {'number': 7, 'base': {'sha': 'a' * 40},
                                  'head': {'sha': 'c' * 40, 'repo': {'full_name': 'owner/fork'}}}}
        run = dict(self.run, id=20, head_sha='c' * 40, pull_requests=[])
        api = self.fake_api([run], {})
        parents = (' '.join(('e' * 40, 'b' * 40, 'c' * 40)) + '\n').encode()
        with patch.dict(os.environ, env), patch.object(CI, 'git', return_value=parents) as git, \
                patch.object(CI, 'tree_inputs', return_value=b'input'):
            self.assertEqual('b' * 40, CI.current_context(api, event, self.flags)['base'])
            run['head_sha'] = 'e' * 40
            self.assertEqual('b' * 40, CI.current_context(api, event, self.flags)['base'])
            with patch.dict(os.environ, GITHUB_REF='refs/heads/main'), self.assertRaises(ValueError):
                CI.current_context(api, event, self.flags)
            for malformed in (parents.replace(b'c', b'f'), parents.rsplit(b' ', 1)[0]):
                git.return_value = malformed
                with self.assertRaisesRegex(ValueError, 'two-parent merge'):
                    CI.current_context(api, event, self.flags)

    def test_roadmap_exemption_is_limited_to_docs_gate_inputs(self):
        for path in ('v1.json', 'by-area.md', 'by-stage.md', 'by-phase.md'):
            self.assertTrue(CI.documentation_only('docs/roadmap/' + path, '100644'))
            self.assertFalse(CI.documentation_only('docs/roadmap/' + path, '120000'))
        self.assertFalse(CI.documentation_only('docs/roadmap/unknown.json', '100644'))

    def test_every_real_job_must_succeed(self):
        for index in range(len(self.jobs)):
            for result in ('skipped', 'failure', 'cancelled', None):
                jobs = copy.deepcopy(self.jobs)
                jobs[index]['conclusion'] = result
                self.assertFalse(CI.valid_evidence(self.run, jobs, self.context, self.flags,
                                                   lambda head, merge, base, flags: 'd' * 64))
        self.jobs.pop()
        self.assertFalse(self.valid())

    def test_identity_and_status_are_bound(self):
        for key, value in [('event', 'push'), ('workflow_id', 8), ('status', 'in_progress'),
                           ('conclusion', 'cancelled'), ('display_title', 'CI pull_request PR 8'),
                           ('head_repository', {'full_name': 'other/fork'}),
                           ('repository', {'full_name': 'other/repo'}), ('run_attempt', 0),
                           ('path', '.github/workflows/other.yml'), ('head_sha', 'bad')]:
            with self.subTest(key=key):
                run = {**self.run, key: value}
                self.assertFalse(CI.valid_evidence(run, self.jobs, self.context, self.flags,
                                                   lambda head, merge, base, flags: 'd' * 64))

    def test_marker_cannot_replace_git_tree_evidence(self):
        self.assertFalse(CI.valid_evidence(self.run, self.jobs, self.context, self.flags,
                                           lambda head, merge, base, flags: 'e' * 64))
        self.context['base'] = 'f' * 40
        self.assertFalse(self.valid())

    def test_duplicate_job_is_ambiguous(self):
        self.jobs.append(self.jobs[0].copy())
        self.assertFalse(self.valid())

    def test_safe_document_allowlist_and_unknown_inputs(self):
        for path in ('README.md', 'README_CN.md', 'CONTRIBUTING.md', 'docs/specs/active/0293-example.md',
                     'docs/architecture/compiler.md', 'docs/archive/specs/0001-old.md'):
            self.assertTrue(CI.documentation_only(path, '100644'))
        for path in ('Cargo.lock', 'Cargo.notes.md', 'LICENSE.md', '.cargo/config.toml', 'other/unknown.md',
                     'docs/guide/01-lexical.md', 'docs/compiler-specs/checker.md',
                     'docs/tutorials/start.md', 'docs/development/preview-candidate.md',
                     'crates/lang-std/koven/test.ko', 'scripts/check_docs.py',
                     '.github/workflows/ci.yml', 'docs/specs/example.py'):
            self.assertFalse(CI.documentation_only(path, '100644'))
        self.assertFalse(CI.documentation_only('README.md', '120000'))

    def test_required_jobs_follow_existing_path_flags(self):
        self.assertEqual(set(), CI.required_job_names(dict(DUAL, rust='false', preview='false', editors='false')))
        self.assertEqual({'Editor lexical contracts'}, CI.required_job_names(dict(DUAL, rust='false', preview='false', editors='true')))
        self.assertEqual(12, len(CI.required_job_names(dict(DUAL, rust='true', preview='true', editors='false'))))

    def test_required_jobs_match_workflow_names_and_matrix_for_every_flag_combination(self):
        for values in itertools.product(('false', 'true'), repeat=4):
            flags = dict(zip(('rust', 'preview', 'editors', 'macos'), values), host_policy_version='3')
            with self.subTest(flags=flags):
                self.assertEqual(workflow_job_names(flags), CI.required_job_names(flags))

    def test_retired_editor_name_cannot_replace_current_contract(self):
        self.assertTrue(self.valid())
        for job in self.jobs:
            if job['name'] == 'Editor lexical contracts':
                job['name'] = 'Tree-sitter CLI Corpus'
        self.assertFalse(self.valid())

    def test_macos_15_jobs_are_required_and_retired_14_evidence_is_rejected(self):
        expected = {f'{name} (macos-15)' for name in (
            'Workspace Check & Clippy', 'Targeted Tests',
            'Targeted Tests D10 & E2',
            'Preview Producer', 'Preview Independent Consumer')}
        self.assertEqual(expected, {name for name in CI.required_job_names(self.flags)
                                    if '(macos-' in name})
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/ci.yml').read_text()
        self.assertEqual(2, workflow.count(DYNAMIC_OS))
        self.assertEqual(3, workflow.count('runs-on: macos-15'))
        for name in ('Preview Producer', 'Preview Independent Consumer'):
            self.assertIn(f'name: {name} (macos-15)', workflow)
        self.assertNotIn('macos-14', workflow)
        self.assertNotIn('macos-latest', workflow)
        self.assertTrue(self.valid())
        jobs = copy.deepcopy(self.jobs)
        for job in jobs:
            job['name'] = job['name'].replace('(macos-15)', '(macos-14)')
        self.assertFalse(CI.valid_evidence(self.run, jobs, self.context, self.flags,
                                         lambda head, merge, base, flags: 'd' * 64))

    def test_ubuntu_24_core_evidence_cannot_satisfy_26_jobs(self):
        jobs = copy.deepcopy(self.jobs)
        for job in jobs:
            job['name'] = job['name'].replace('(ubuntu-26.04)', '(ubuntu-24.04)')
        self.assertFalse(CI.valid_evidence(self.run, jobs, self.context, self.flags,
                                         lambda head, merge, base, flags: 'd' * 64))

    def test_history_search_reaches_physical_baseline_not_reuse_marker(self):
        reused = {**self.run, 'id': 15}
        api = self.fake_api([reused, self.run], {15: [], 10: self.jobs})
        with patch.object(CI, 'fingerprint', return_value='d' * 64):
            found, reason = CI.find_evidence(api, self.context, self.flags)
        self.assertEqual(10, found['id'])
        self.assertIn('physical', reason)

    def fake_api(self, runs, jobs):
        class FakeApi:
            def get(inner, path):
                if path.startswith('workflows/'):
                    return {'workflow_runs': runs, 'total_count': len(runs)}
                return next(run for run in runs if str(run['id']) == path.split('/')[-1])

            def jobs(inner, run):
                return jobs[run['id']]
        return FakeApi()

    def test_newer_unsuccessful_same_pr_blocks_old_success(self):
        for state, conclusion in (('in_progress', None), ('completed', 'failure'),
                                  ('queued', None), ('completed', 'cancelled')):
            newer = {**self.run, 'id': 15, 'status': state, 'conclusion': conclusion}
            api = self.fake_api([self.run, newer], {10: self.jobs})
            found, reason = CI.find_evidence(api, self.context, self.flags)
            self.assertIsNone(found)
            self.assertIn('not succeeded', reason)

    def test_missing_job_diagnostic_is_not_hidden_by_an_older_failure(self):
        self.jobs = [job for job in self.jobs if job['name'] != 'Editor lexical contracts']
        older_failure = {**self.run, 'id': 5, 'conclusion': 'failure'}
        api = self.fake_api([older_failure, self.run], {10: self.jobs})
        output = io.StringIO()
        with redirect_stdout(output):
            found, reason = CI.find_evidence(api, self.context, self.flags)
        self.assertIsNone(found)
        self.assertIn('run 10', reason)
        self.assertIn('missing required jobs: Editor lexical contracts', reason)
        self.assertIn('run 5', reason)
        self.assertNotIn('newer same-PR', reason)
        trace = [json.loads(line) for line in output.getvalue().splitlines()]
        self.assertEqual([10, 5], [entry['run_id'] for entry in trace])
        self.assertEqual(['rejected', 'blocked'], [entry['decision'] for entry in trace])
        self.assertEqual(1, trace[0]['run_attempt'])
        self.assertEqual('a' * 40, trace[0]['head_sha'])
        self.assertIn('Editor lexical contracts', trace[0]['reason'])
        self.assertEqual('failure', trace[1]['conclusion'])

    def test_unsuccessful_job_diagnostic_identifies_exact_job_and_status(self):
        for job in self.jobs:
            if job['name'] == 'Editor lexical contracts':
                job['conclusion'] = 'skipped'
        output = io.StringIO()
        with redirect_stdout(output):
            found, reason = CI.find_evidence(self.fake_api([self.run], {10: self.jobs}),
                                             self.context, self.flags)
        self.assertIsNone(found)
        self.assertIn('Editor lexical contracts (status=completed, conclusion=skipped)', reason)
        self.assertEqual('rejected', json.loads(output.getvalue())['decision'])

    def test_selected_candidate_rejection_keeps_detailed_reason(self):
        self.jobs = []
        output = io.StringIO()
        with redirect_stdout(output):
            found, reason = CI.find_evidence(self.fake_api([self.run], {10: self.jobs}),
                                             self.context, self.flags, 10)
        self.assertIsNone(found)
        self.assertIn('selected evidence no longer valid', reason)
        self.assertIn('run 10', reason)
        self.assertIn('expected one evidence marker, found 0', reason)

    def test_push_other_pr_and_current_run_never_supply_evidence(self):
        for run in ({**self.run, 'event': 'push'}, {**self.run, 'display_title': 'CI pull_request PR 8'},
                    {**self.run, 'id': self.context['run_id']}):
            found, _ = CI.find_evidence(self.fake_api([run], {}), self.context, self.flags)
            self.assertIsNone(found)

    def test_final_recheck_refreshes_newer_success_before_crossing_it(self):
        newer = {**self.run, 'id': 15}
        api = self.fake_api([newer, self.run], {10: self.jobs})
        original = api.get
        def refreshed(path):
            if path == 'runs/15':
                return {**newer, 'status': 'in_progress', 'run_attempt': 2}
            return original(path)
        with patch.object(api, 'get', side_effect=refreshed):
            found, reason = CI.find_evidence(api, self.context, self.flags, 10)
        self.assertIsNone(found)
        self.assertIn('changed', reason)

    def test_verify_selected_rejects_changed_attempt_and_current_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            event = Path(directory) / 'event'
            event.write_text('{}')
            env = dict(GITHUB_EVENT_NAME='pull_request', GITHUB_REPOSITORY='owner/repo',
                       GITHUB_API_URL='https://api.github.com', GITHUB_EVENT_PATH=str(event))
            outputs = dict(self.flags, fingerprint='d' * 64, reuse_run='10', reuse_attempt='1')
            with patch.dict(os.environ, env), patch.object(CI, 'current_context', return_value=self.context), patch.object(CI, 'find_evidence', return_value=(self.run, 'verified')):
                self.assertTrue(CI.verify_selected(outputs))
                self.assertFalse(CI.verify_selected({**outputs, 'fingerprint': 'e' * 64}))
                self.assertFalse(CI.verify_selected({**outputs, 'reuse_attempt': '2'}))

    def test_incomplete_run_page_cannot_hide_a_newer_failure(self):
        api = self.fake_api([self.run], {10: self.jobs})
        with patch.object(api, 'get', return_value={'workflow_runs': [self.run], 'total_count': 2}):
            with self.assertRaises(ValueError):
                CI.find_evidence(api, self.context, self.flags)

    def test_final_recheck_must_find_exact_selected_run(self):
        with patch.object(CI, 'fingerprint', return_value='d' * 64):
            api = self.fake_api([self.run], {10: self.jobs})
            self.assertIsNone(CI.find_evidence(api, self.context, self.flags, 11)[0])
            self.assertEqual(10, CI.find_evidence(api, self.context, self.flags, 10)[0]['id'])

    def test_attempt_specific_job_page_must_be_complete(self):
        with patch.dict(os.environ, {'GITHUB_API_URL': 'https://api.github.com'}):
            api = CI.Actions('owner/repo')
        with patch.object(api, 'get', return_value={'total_count': 2, 'jobs': [{}]}) as request:
            with self.assertRaises(ValueError):
                api.jobs({**self.run, 'run_attempt': 3})
            self.assertEqual('runs/10/attempts/3/jobs?per_page=100', request.call_args.args[0])

    def test_api_error_falls_back_without_leaking_token(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / 'output'
            summary = Path(directory) / 'summary'
            event = Path(directory) / 'event'
            event.write_text('{}')
            environment = dict(GITHUB_EVENT_NAME='pull_request', GITHUB_REPOSITORY='owner/repo',
                               GITHUB_SERVER_URL='https://github.com', GITHUB_API_URL='https://api.github.com',
                               GITHUB_EVENT_PATH=str(event), GITHUB_OUTPUT=str(output),
                               GITHUB_STEP_SUMMARY=str(summary), CI_RUST='true', CI_EDITORS='false', CI_PREVIEW='false',
                               CI_MACOS='true', CI_HOST_POLICY_VERSION='3')
            with patch.dict(os.environ, environment), patch.object(CI, 'current_context', side_effect=OSError('secret-token')):
                CI.main()
            self.assertIn('reuse=false', output.read_text())
            self.assertNotIn('secret-token', summary.read_text())
            self.assertIn('evidence unavailable', summary.read_text())

    def test_workflow_wiring_preserves_paths_and_independent_summary(self):
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/ci.yml').read_text()
        self.assertIn('rust: ${{ steps.filter.outputs.rust }}', workflow)
        self.assertIn('CI_MACOS:', workflow)
        self.assertIn('CI_HOST_POLICY_VERSION:', workflow)
        self.assertIn('reuse: ${{ steps.reuse.outputs.reuse }}', workflow)
        self.assertEqual(2, workflow.count('actions: read'))
        self.assertIn('run-name: CI ${{ github.event_name }} PR ${{ github.event.pull_request.number || 0 }}', workflow)
        self.assertNotIn('pull_request_target', workflow)
        def job(name):
            return re.split(r'^  [a-z][a-z-]+:\s*$',
                            re.split(r'^  ' + name + r':\s*$', workflow, flags=re.M)[1],
                            maxsplit=1, flags=re.M)[0]
        self.assertNotIn('outputs.reuse', job('docs'))
        self.assertNotIn('outputs.docs_only', job('docs'))
        self.assertIn('HOST_REASON: ${{ steps.host.outputs.reason }}', workflow)
        self.assertIn('"$HOST_REASON" != documentation-only', workflow)
        self.assertIn("docs_only: ${{ steps.host.outputs.reason == 'documentation-only'", workflow)
        for name in ('editors', 'fmt', 'clippy', 'test', 'test-d10', 'test-e2', 'test-macos-d10-e2',
                     'preview-macos-produce', 'preview-linux-produce'):
            self.assertIn("needs.changes.outputs.docs_only != 'true'", job(name))
            self.assertIn("needs.changes.outputs.reuse != 'true'", job(name))
        self.assertIn('python3 -m unittest discover -s scripts/tests -v', workflow)
        self.assertIn("github.event_name == 'pull_request' || needs.changes.outputs.docs", workflow)
        for path in ('docs/guide/**', 'docs/compiler-specs/**', 'scripts/**'):
            self.assertIn("- '" + path + "'", workflow.split('            rust:\n')[1].split('            editors:\n')[0])


class GitInputTests(unittest.TestCase):
    def test_ordinary_git_docs_commit_preserves_key_but_code_mode_and_base_do_not(self):
        with tempfile.TemporaryDirectory() as directory:
            def git(*args, text=True, input=None):
                return subprocess.check_output(['git', '-C', directory, *args], text=text, input=input,
                                               stderr=subprocess.PIPE).strip()
            git('init', '-q')
            git('config', 'user.email', 'fixture@example.invalid')
            git('config', 'user.name', 'Fixture')
            root = Path(directory)
            (root / 'source.rs').write_text('fn main() {}\n')
            (root / 'README.md').write_text('first\n')
            git('add', '.')
            git('commit', '-qm', 'base')
            base = git('rev-parse', 'HEAD')
            (root / 'source.rs').write_text('fn main() { println!("hello"); }\n')
            git('commit', '-qam', 'code')
            head = git('rev-parse', 'HEAD')
            merge = git('commit-tree', git('rev-parse', 'HEAD^{tree}'), '-p', base, '-p', head, input='merge\n')
            def in_repo(*args):
                return subprocess.check_output(['git', '-C', directory, *args], stderr=subprocess.PIPE)
            with patch.object(CI, 'git', side_effect=in_repo):
                before = CI.fingerprint(head, merge, base, DUAL)
                (root / 'README.md').write_text('second\n')
                git('commit', '-qam', 'docs')
                later = git('rev-parse', 'HEAD')
                later_merge = git('commit-tree', git('rev-parse', 'HEAD^{tree}'), '-p', base, '-p', later, input='merge docs\n')
                self.assertEqual(before, CI.fingerprint(later, later_merge, base, DUAL))
                with self.assertRaises(ValueError):
                    CI.fingerprint(later, later_merge, head, DUAL)
                (root / 'source.rs').chmod(0o755)
                git('add', '.')
                git('commit', '-qm', 'mode')
                mode_head = git('rev-parse', 'HEAD')
                mode_merge = git('commit-tree', git('rev-parse', 'HEAD^{tree}'), '-p', base, '-p', mode_head, input='merge mode\n')
                self.assertNotEqual(before, CI.fingerprint(mode_head, mode_merge, base, DUAL))


class ArchiveGitInputTests(unittest.TestCase):
    """Real Git trees keep the inventory exemption bounded to ordinary documents."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git('init', '-q')
        self.git('config', 'user.email', 'fixture@example.invalid')
        self.git('config', 'user.name', 'Fixture')
        self.git('config', 'commit.gpgsign', 'false')
        self.write('source.rs', 'fn main() {}\n')
        self.write('scripts/check_docs.py', '# Fixed inventory validation logic.\n')
        self.write('docs/archive/specs/0293-pr-code-ci-reuse.md',
                   '# SPEC-0293: PR code CI reuse\n\n| 状态 | done |\n')
        self.write_lifecycle(archived=False)
        self.base = self.commit('base')
        self.write('source.rs', 'fn main() { println!("ready"); }\n')
        self.head = self.commit('code')
        self.merge = self.merge_commit(self.head)
        redirect = patch.object(CI, 'git', side_effect=lambda *args: subprocess.check_output(
            ['git', '-C', str(self.root), *args], stderr=subprocess.PIPE))
        redirect.start()
        self.addCleanup(redirect.stop)
        self.before = CI.fingerprint(self.head, self.merge, self.base, DUAL)
        self.write_lifecycle(archived=True)
        self.archived_head = self.commit('archive Spec and declared inventory')
        self.archived_merge = self.merge_commit(self.archived_head)

    def git(self, *args, input=None):
        return subprocess.check_output(['git', '-C', str(self.root), *args],
                                       text=True, input=input, stderr=subprocess.PIPE).strip()

    def write(self, path, text):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding='utf-8')

    def commit(self, message):
        self.git('add', '-A')
        self.git('commit', '-qm', message)
        return self.git('rev-parse', 'HEAD')

    def merge_commit(self, head, *, base=None, tree=None):
        return self.git('commit-tree', tree or self.git('rev-parse', f'{head}^{{tree}}'),
                        '-p', base or self.base, '-p', head, input='synthetic PR merge\n')

    def write_lifecycle(self, *, archived):
        filename = '0304-spec-archive-inventory.md'
        active = self.root / 'docs/specs/active' / filename
        if archived:
            active.unlink()
        target = ('docs/archive/specs/' if archived else 'docs/specs/active/') + filename
        status = 'done' if archived else 'in-progress'
        self.write(target, '# SPEC-0304: Spec archive inventory\n\n'
                   f'| 状态 | {status} |\n| 前置 Spec | SPEC-0293 |\n')
        inventory = {'active': [] if archived else ['0304'],
                     'archived': ['0293', '0304'] if archived else ['0293']}
        self.write('docs/specs/inventory.md', '# Spec inventory\n\n```json\n'
                   + json.dumps(inventory, indent=2) + '\n```\n')
        link = ('../archive/specs/' if archived else 'active/') + filename
        self.write('docs/specs/README.md', f'# Specs\n\n[SPEC-0304: {status}]({link})\n')
        self.write('docs/archive/README.md', '# Archive\n\n'
                   + (f'[SPEC-0304](specs/{filename})\n' if archived else 'SPEC-0304 is active.\n'))
        partition = 'archive' if archived else 'active'
        for path in ('docs/specs/dependency-graph', 'docs/archive/specs/dependency-graph-full'):
            self.write(path + '.md', f'# Spec dependencies\n\nSPEC-0293 → SPEC-0304 ({partition})\n')
            self.write(path + '.svg', '<svg xmlns="http://www.w3.org/2000/svg">'
                       f'<text>0293 → 0304 ({partition})</text></svg>\n')

    def test_archive_inventory_indexes_and_graphs_preserve_both_code_trees(self):
        changed = set(self.git('diff', '--name-only', '--no-renames',
                               self.head, self.archived_head).splitlines())
        self.assertEqual({
            'docs/specs/active/0304-spec-archive-inventory.md',
            'docs/archive/specs/0304-spec-archive-inventory.md',
            'docs/specs/inventory.md', 'docs/specs/README.md', 'docs/archive/README.md',
            'docs/specs/dependency-graph.md', 'docs/specs/dependency-graph.svg',
            'docs/archive/specs/dependency-graph-full.md',
            'docs/archive/specs/dependency-graph-full.svg',
        }, changed)
        self.assertTrue(self.git('ls-tree', self.archived_head, 'docs/specs/inventory.md')
                        .startswith('100644 blob '))
        self.assertNotEqual(self.head, self.archived_head)
        self.assertNotEqual(self.merge, self.archived_merge)
        self.assertEqual(CI.tree_inputs(self.head), CI.tree_inputs(self.archived_head))
        self.assertEqual(CI.tree_inputs(self.merge), CI.tree_inputs(self.archived_merge))
        self.assertEqual(self.before, CI.fingerprint(
            self.archived_head, self.archived_merge, self.base, DUAL))

    def test_inventory_executable_and_symlink_modes_are_code_inputs(self):
        path = 'docs/specs/inventory.md'
        for mode in ('100755', '120000'):
            with self.subTest(mode=mode):
                self.git('reset', '--hard', self.archived_head)
                if mode == '100755':
                    self.git('update-index', '--chmod=+x', path)
                else:
                    blob = self.git('hash-object', '-w', '--stdin', input='README.md\n')
                    self.git('update-index', '--cacheinfo', mode, blob, path)
                self.git('commit', '-qm', f'inventory mode {mode}')
                head = self.git('rev-parse', 'HEAD')
                self.assertTrue(self.git('ls-tree', head, path).startswith(f'{mode} blob '))
                self.assertNotEqual(self.before, CI.fingerprint(
                    head, self.merge_commit(head), self.base, DUAL))

    def test_checker_unknown_extensions_and_guide_remain_code_inputs(self):
        for path, content in (
            ('scripts/check_docs.py', '# Only an inventory-maintenance comment changed.\n'),
            ('scripts/check_docs.py', 'EXPECTED_ACTIVE_SPEC_IDS = frozenset()\n'),
            ('docs/specs/inventory.json', '{"active": [], "archived": ["0293", "0304"]}\n'),
            ('docs/specs/inventory.py', 'active = []\n'),
            ('docs/guide/01-lexical.md', '# Guide semantics\n'),
        ):
            with self.subTest(path=path, content=content):
                self.git('reset', '--hard', self.archived_head)
                self.write(path, content)
                head = self.commit('non-exempt input')
                self.assertNotEqual(self.before, CI.fingerprint(
                    head, self.merge_commit(head), self.base, DUAL))

    def test_changed_base_requires_code_ci_even_with_identical_code_trees(self):
        base = self.git('commit-tree', self.git('rev-parse', f'{self.base}^{{tree}}'),
                        '-p', self.base, input='new base identity\n')
        merge = self.merge_commit(self.archived_head, base=base)
        self.assertEqual(CI.tree_inputs(self.archived_merge), CI.tree_inputs(merge))
        self.assertNotEqual(self.before, CI.fingerprint(self.archived_head, merge, base, DUAL))
        with self.assertRaises(ValueError):
            CI.fingerprint(self.archived_head, self.archived_merge, base, DUAL)

    def test_merge_only_code_change_cannot_reuse_the_head_fingerprint(self):
        self.write('source.rs', 'fn main() { println!("merge-only change"); }\n')
        self.git('add', 'source.rs')
        merge = self.merge_commit(self.archived_head, tree=self.git('write-tree'))
        self.assertEqual(self.archived_head, self.git('rev-parse', 'HEAD'))
        self.assertEqual(CI.tree_inputs(self.head), CI.tree_inputs(self.archived_head))
        self.assertNotEqual(CI.tree_inputs(self.archived_merge), CI.tree_inputs(merge))
        self.assertNotEqual(self.before, CI.fingerprint(self.archived_head, merge, self.base, DUAL))


if __name__ == '__main__':
    unittest.main()
