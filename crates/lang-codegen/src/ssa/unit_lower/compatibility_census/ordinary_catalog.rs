//! Strict case accounting for the raw single-source SSA census only.
//! Canonical stdlib and prepared-resource cases retain separate scope labels.
use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejection, SourceRejectionKind};
use lang_frontend::{
    diagnostic::Severity, ownership_checking::OwnershipDeferredReason, parser::Expression,
};
use std::collections::{BTreeMap, BTreeSet};

const CATALOG: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../conformance/ordinary-unit-census.tsv"
));

struct Case {
    kind: &'static str,
    codes: &'static str,
    scope: &'static str,
    expected: &'static str,
}

pub(super) struct Ledger {
    expected: BTreeMap<&'static str, Case>,
    observed: BTreeSet<&'static str>,
    failures: Vec<String>,
    scopes: BTreeMap<(&'static str, &'static str), usize>,
}

impl Ledger {
    pub(super) fn new() -> Self {
        let mut lines = CATALOG.lines();
        assert_eq!(
            lines.next(),
            Some("# relative\tkind\tsource_sha256\texpected_diagnostics\tscope\traw_observation")
        );
        let mut expected = BTreeMap::new();
        for line in lines {
            let [relative, kind, sha, codes, scope, observation] =
                line.split('\t').collect::<Vec<_>>()[..]
            else {
                panic!("malformed ordinary Unit scope row: {line}")
            };
            // The existing Python conformance expectations gate binds these
            // SHA-256 values to the semantic catalogue and source bytes.
            // This ignored Rust census validates only the lexical SHA field;
            // it does not rehash the source or replace that independent gate.
            assert!(sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(matches!(kind, "run_ok" | "runtime_abort" | "compile_fail"));
            let valid = match (scope, kind) {
                ("raw", "run_ok" | "runtime_abort") => {
                    codes == "-" && observation == "ssa-verified"
                }
                ("raw", "compile_fail") => observation
                    .strip_prefix("diagnostic:")
                    .and_then(|value| value.split_once(':'))
                    .is_some_and(|(stage, code)| {
                        matches!(stage, "parse" | "names" | "types" | "ownership")
                            && codes.split(',').next() == Some(code)
                    }),
                ("canonical", "run_ok") => {
                    codes == "-"
                        && matches!(
                            observation,
                            "diagnostic:names:L0148"
                                | "diagnostic:names:L0080"
                                | "diagnostic:types:L0165"
                        )
                }
                ("canonical", "compile_fail") => matches!(
                    (relative, codes, observation),
                    (
                        "probes/z05_neg_redeclare_result.ko",
                        "L0150",
                        "ssa-verified"
                    ) | (
                        "probes/z20_neg_discard_result.ko",
                        "L0171",
                        "diagnostic:names:L0080"
                    )
                ),
                ("prepared", "run_ok") => {
                    matches!(
                        relative,
                        "probes/z43_when_resource_custody.ko"
                            | "programs/enum_resource_custody/main.ko"
                    ) && codes == "-"
                        && observation == "prepared-unavailable"
                }
                _ => false,
            };
            assert!(valid, "invalid scope expectation: {line}");
            assert!(
                expected
                    .insert(
                        relative,
                        Case {
                            kind,
                            codes,
                            scope,
                            expected: observation,
                        },
                    )
                    .is_none(),
                "duplicate catalogue key {relative}"
            );
        }
        assert!(!expected.is_empty());
        Self {
            expected,
            observed: BTreeSet::new(),
            failures: Vec::new(),
            scopes: BTreeMap::new(),
        }
    }

    pub(super) fn frontend(&mut self, relative: &str, source: &str, error: &SourceRejection) {
        let case = &self.expected[relative];
        let observed = match &error.kind {
            SourceRejectionKind::Diagnostics => {
                if let Some((stage, primary)) = error.report.diagnostics.first() {
                    let source_id = primary.primary_span().source_id();
                    if primary.severity() != Severity::Error
                        || error.sources.source_text(source_id) != Ok(source)
                    {
                        self.failures.push(format!(
                            "{relative}: primary diagnostic not an error in the actual source"
                        ));
                    }
                    if case.scope == "raw" && case.kind == "compile_fail" {
                        // Authenticate every declared diagnostic against the
                        // expected phase, same source identity and Error severity.
                        // The primary stage itself must match case.expected in record().
                        // Unlisted extra diagnostics are not reclassified as expected.
                        let expected_stage = case
                            .expected
                            .strip_prefix("diagnostic:")
                            .and_then(|value| value.split_once(':'))
                            .map(|(phase, _)| phase)
                            .expect("validated raw diagnostic catalogue row");
                        for code in case.codes.split(',') {
                            let found =
                                error.report.diagnostics.iter().any(|(phase, diagnostic)| {
                                    *phase == expected_stage
                                        && diagnostic.code().to_string() == code
                                        && diagnostic.severity() == Severity::Error
                                        && diagnostic.primary_span().source_id() == source_id
                                        && error
                                            .sources
                                            .source_text(diagnostic.primary_span().source_id())
                                            == Ok(source)
                                });
                            if !found {
                                self.failures.push(format!(
                                    "{relative}: missing authenticated {expected_stage}:{code} error in {source_id:?}; actual diagnostics: {:?}",
                                    error.report.diagnostics
                                ));
                            }
                        }
                    }
                    format!("diagnostic:{stage}:{}", primary.code())
                } else {
                    "diagnostics-without-primary".to_owned()
                }
            }
            SourceRejectionKind::IncompleteBasicOwnership(recovery) => {
                let [source_unit] = recovery.names.names().index().source_units() else {
                    panic!("{relative}: raw recovery must represent one actual source")
                };
                let deferred = recovery.owned.deferred();
                println!("ordinary-scope-deferred\t{relative}\t{deferred:?}");
                if error.report.diagnostics.is_empty()
                    && source_unit.source_id() == recovery.parsed.source_id()
                    && error.sources.source_text(source_unit.source_id()) == Ok(source)
                    && matches!(deferred, [row] if row.reason() == OwnershipDeferredReason::ResourceLifetime
                        && row.expression().source_unit() == source_unit.id()
                        && recovery.parsed.ast().expressions().get(row.expression().expression())
                            .is_ok_and(|node| matches!(node.payload(), Expression::When { .. })))
                {
                    "prepared-unavailable".to_owned()
                } else {
                    format!("unexplained-incomplete-basic:{deferred:?}")
                }
            }
        };
        self.record(relative, &observed);
    }

    pub(super) fn record(&mut self, relative: &str, actual: &str) {
        let (key, case) = self
            .expected
            .get_key_value(relative)
            .unwrap_or_else(|| panic!("unregistered ordinary Unit case {relative}"));
        assert!(
            self.observed.insert(*key),
            "duplicate actual case {relative}"
        );
        println!(
            "ordinary-scope-case\t{relative}\t{}\t{}\t{actual}\t{}",
            case.scope, case.kind, case.expected
        );
        if actual != case.expected {
            self.failures.push(format!(
                "{relative}: scope={} semantic={} expected raw={} actual={actual}",
                case.scope, case.kind, case.expected
            ));
            return;
        }
        // Only raw cases acquire a raw expectation match. The remaining
        // scopes may match the observed limitation, never the language oracle.
        *self.scopes.entry((case.scope, case.kind)).or_default() += 1;
    }

    pub(super) fn finish(self) {
        let missing = self
            .expected
            .keys()
            .copied()
            .filter(|relative| !self.observed.contains(relative))
            .collect::<Vec<_>>();
        println!("ordinary-scope-matched\t{:?}", self.scopes);
        assert!(
            missing.is_empty(),
            "missing ordinary Unit cases: {missing:?}"
        );
        assert!(
            self.failures.is_empty(),
            "ordinary Unit expectation failures: {:#?}",
            self.failures
        );
    }
}
