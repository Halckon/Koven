//! CI-only final publication guard and real-source inputs for the assignment guard.
use super::*;
use crate::{
    ast::ExpressionId,
    lexer::lex,
    name_resolution::{SourceUnitId, index_compilation_unit, resolve_compilation_unit_names},
    parser::{Item, NameMarker, ParsedFile, parse_file},
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};
use std::collections::BTreeMap;

mod ownership_environment {
    use crate as lang_frontend;
    include!("../../../tests/support/ownership_environment.rs");
}

const BODY: &str = r#"
fun identity(own item: String): String = item
fun run(): Unit {
    val seed = "kept"
    var source = identity(seed)
    val delivered = identity(source)
}
"#;

// All helpers remain within this cfg(test) subtree. No test-only production mutator.
pub(super) struct Fixture {
    pub(super) sources: SourceMap,
    pub(super) parsed: Vec<ParsedFile>,
    paths: Vec<String>,
    source_root: Option<&'static str>,
    builtin_result: Option<usize>,
    pub(super) names: ValidatedCompilationUnitNames,
    pub(super) typed: ValidatedCompilationUnitTypes,
    pub(super) environment: TypeEnvironment,
}

impl Fixture {
    pub(super) fn new(texts: &[(&str, &str)]) -> Self {
        Self::with_setup(texts, &[], Some("root"), standard_environments())
    }

    pub(super) fn range_source(texts: &[(&str, &str)], index: usize) -> Self {
        Self::with_setup(texts, &[index], Some("root"), standard_environments())
    }

    pub(super) fn range_prefix_source(path: &str, text: &str, rooted: bool) -> Self {
        Self::with_setup(
            &[(path, text)],
            &[0],
            rooted.then_some("std"),
            standard_environments(),
        )
    }

    pub(super) fn range_receiver_source(path: &str, text: &str, rooted: bool) -> Self {
        Self::with_range_setup(
            &[(path, text)],
            &[0],
            &[0],
            rooted.then_some("root"),
            standard_environments(),
        )
    }

    /// Load the same rooted app and real standard provider used by ordinary
    /// paired Range lowering; only the provider receives host authorization.
    pub(super) fn paired_range_sources(app: &str, provider: &str) -> Self {
        Self::with_range_setup(
            &[
                ("app/main.ko", app),
                ("koven/algorithms/ranges.ko", provider),
            ],
            &[1],
            &[1],
            Some("root"),
            standard_environments(),
        )
    }

    pub(super) fn standard_source(path: &str, text: &str, rooted: bool) -> Self {
        Self::with_setup(
            &[(path, text)],
            &[],
            rooted.then_some("root"),
            standard_environments(),
        )
    }

    /// Real Result requires a rooted provider in addition to the user source.
    /// Match the ordinary single-file/project source layouts; never authorize
    /// a declaration supplied by the application text.
    pub(super) fn standard_result_source(path: &str, text: &str, root: &'static str) -> Self {
        const RESULT_PATH: &str = "koven/core/result.ko";
        const RESULT: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lang-std/koven/core/result.ko"
        ));
        Self::with_authenticated_setup(
            &[(path, text), (RESULT_PATH, RESULT)],
            &[],
            &[],
            Some(root),
            Some(1),
            standard_environments(),
        )
    }

    pub(super) fn ownership_source(text: &str, rooted: bool) -> Self {
        Self::with_setup(
            &[("ownership.ko", text)],
            &[],
            rooted.then_some("root"),
            ownership_environment::environments(),
        )
    }

    fn with_setup(
        texts: &[(&str, &str)],
        range_sources: &[usize],
        source_root: Option<&'static str>,
        environments: (crate::name_resolution::NameEnvironment, TypeEnvironment),
    ) -> Self {
        Self::with_range_setup(texts, range_sources, &[], source_root, environments)
    }

    fn with_range_setup(
        texts: &[(&str, &str)],
        range_sources: &[usize],
        extension_sources: &[usize],
        source_root: Option<&'static str>,
        environments: (crate::name_resolution::NameEnvironment, TypeEnvironment),
    ) -> Self {
        Self::with_authenticated_setup(
            texts,
            range_sources,
            extension_sources,
            source_root,
            None,
            environments,
        )
    }

    fn with_authenticated_setup(
        texts: &[(&str, &str)],
        range_sources: &[usize],
        extension_sources: &[usize],
        source_root: Option<&'static str>,
        builtin_result: Option<usize>,
        (mut ne, mut environment): (crate::name_resolution::NameEnvironment, TypeEnvironment),
    ) -> Self {
        let mut sources = SourceMap::new();
        let parsed = texts
            .iter()
            .map(|(path, text)| {
                let source = sources.add_source(*path, *text).unwrap();
                let lexed = lex(&sources, source).unwrap();
                assert!(lexed.diagnostics().is_empty(), "{:?}", lexed.diagnostics());
                let parsed = parse_file(&sources, &lexed).unwrap();
                assert!(
                    parsed.diagnostics().is_empty(),
                    "{:?}",
                    parsed.diagnostics()
                );
                parsed
            })
            .collect::<Vec<_>>();
        let paths = texts
            .iter()
            .map(|(path, _)| (*path).to_owned())
            .collect::<Vec<_>>();
        let inputs = Self::fixture_inputs(&parsed, &paths, source_root, builtin_result);
        if let Some(index) = builtin_result {
            ne.authorize_builtin_source(&sources, parsed[index].source_id())
                .unwrap();
        }
        for &index in range_sources {
            // Authorize the actual loaded SourceId, never a package or path spelling.
            environment
                .authorize_range_source(&sources, parsed[index].source_id())
                .unwrap();
        }
        for &index in extension_sources {
            environment
                .authorize_range_extension_source(&sources, parsed[index].source_id())
                .unwrap();
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &ne).unwrap();
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &environment).unwrap();
        assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
        let complete =
            complete_compilation_unit_types(&sources, &inputs, &names, &environment, &raw).unwrap();
        assert!(complete.is_same_analysis(&raw));
        let typed = raw.validate().unwrap();
        Self {
            sources,
            parsed,
            paths,
            source_root,
            builtin_result,
            names,
            typed,
            environment,
        }
    }

    pub(super) fn inputs(&self) -> Vec<SourceUnitInput<'_>> {
        Self::fixture_inputs(
            &self.parsed,
            &self.paths,
            self.source_root,
            self.builtin_result,
        )
    }

    fn fixture_inputs<'a>(
        parsed: &'a [ParsedFile],
        paths: &'a [String],
        source_root: Option<&'static str>,
        builtin_result: Option<usize>,
    ) -> Vec<SourceUnitInput<'a>> {
        assert!(source_root.is_some() || parsed.len() == 1);
        parsed
            .iter()
            .zip(paths)
            .enumerate()
            .map(|(index, (parsed, path))| {
                if builtin_result == Some(index) {
                    SourceUnitInput::new("koven-std", path, parsed.source_id(), parsed)
                } else {
                    match source_root {
                        Some(root) => SourceUnitInput::new(root, path, parsed.source_id(), parsed),
                        None => SourceUnitInput::memory_document(parsed.source_id(), parsed),
                    }
                }
            })
            .collect()
    }

    pub(super) fn source(&self, index: usize) -> SourceUnitId {
        self.names
            .names()
            .index()
            .source_units()
            .iter()
            .find(|source| source.source_id() == self.parsed[index].source_id())
            .unwrap()
            .id()
    }

    pub(super) fn symbol(&self, index: usize, name: &str) -> UnitSymbolId {
        let source = self.source(index);
        let resolution = self.names.names().source_units()[source.index()].resolution();
        let symbols = resolution
            .symbols()
            .iter()
            .filter(|symbol| symbol.name() == name)
            .collect::<Vec<_>>();
        assert_eq!(symbols.len(), 1, "unique real symbol: {name}");
        UnitSymbolId::new(source, symbols[0].id())
    }

    pub(super) fn local(&self, index: usize, name: &str) -> UnitSymbolId {
        let symbol = self.symbol(index, name);
        let resolution =
            self.names.names().source_units()[symbol.source_unit().index()].resolution();
        let span = resolution.symbols()[symbol.symbol().index()].span();
        assert_eq!(self.parsed[index].ast().items().iter().filter(|(_, node)| {
            matches!(node.payload(), Item::Variable { name: NameMarker::Present(marker), .. } if *marker == span)
        }).count(), 1, "local must have its exact real Variable NameMarker");
        symbol
    }

    pub(super) fn expression(&self, index: usize, text: &str) -> ExpressionId {
        let matches = self.parsed[index]
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (self.sources.slice(node.span()).unwrap() == text).then_some(id)
            })
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1, "unique real expression: {text}");
        matches[0]
    }

    pub(super) fn shared(&self) -> CompilationUnitOwnership {
        analysis::analyze(
            &self.sources,
            &self.inputs(),
            self.names.names(),
            &self.environment,
            self.typed.types(),
            false,
        )
        .unwrap()
    }

    pub(super) fn parts(&self, shared: &CompilationUnitOwnership) -> Parts {
        assert!(shared.is_compatible_with(&self.typed));
        let inputs = self.inputs();
        let arguments = contracts::collect_call_argument_contracts(
            &inputs,
            self.names.names(),
            self.typed.types(),
        )
        .unwrap();
        let receivers = contracts::collect_call_receiver_contracts(
            &inputs,
            self.names.names(),
            self.typed.types(),
        )
        .unwrap();
        assert_eq!(arguments, shared.call_argument_contracts());
        assert_eq!(receivers, shared.call_receiver_contracts());
        let capture = capture::analyze(&inputs, self.names.names(), self.typed.types()).unwrap();
        assert_eq!(capture.captures, shared.captures());
        assert_eq!(capture.closures, shared.closures());
        Parts {
            bindings: shared
                .bindings()
                .iter()
                .map(|binding| (binding.symbol(), *binding))
                .collect(),
            arguments,
            receivers,
            capture,
        }
    }

    // Build the same inputs as ordinary ownership analysis before its refusal clears output.
    // Never reconstruct qualified descriptors from a refused/partial published product.
    pub(super) fn prepublication_parts(&self) -> Parts {
        let inputs = self.inputs();
        let names = self.names.names();
        let typed = self.typed.types();
        Parts {
            bindings: analysis::collect_bindings(&inputs, names, typed).unwrap(),
            arguments: contracts::collect_call_argument_contracts(&inputs, names, typed).unwrap(),
            receivers: contracts::collect_call_receiver_contracts(&inputs, names, typed).unwrap(),
            capture: capture::analyze(&inputs, names, typed).unwrap(),
        }
    }

    pub(super) fn dataflow(&self, parts: &Parts) -> dataflow::Analysis {
        self.dataflow_with_policy(parts, super::finite_route::TestPolicy::Normal)
    }

    pub(super) fn dataflow_with_policy(
        &self,
        parts: &Parts,
        policy: super::finite_route::TestPolicy,
    ) -> dataflow::Analysis {
        dataflow::analyze(
            &self.sources,
            &self.inputs(),
            self.names.names(),
            self.typed.types(),
            false,
            &parts.bindings,
            dataflow::CallInputs::new(&parts.arguments, &parts.receivers),
            dataflow::ClosureInputs::new(
                &parts.capture.captures,
                &parts.capture.closures,
                &parts.capture.transferabilities,
            )
            .with_rotation(
                matches!(policy, super::finite_route::TestPolicy::ObserveRotation)
                    .then_some(dataflow::rotation_candidate::Request::Any),
            ),
            policy,
        )
        .unwrap()
    }

    pub(super) fn publish(
        &self,
        parts: Parts,
        dataflow: dataflow::Analysis,
    ) -> CompilationUnitOwnership {
        CompilationUnitOwnership::new(
            self.typed.types(),
            parts.bindings.into_values().collect(),
            parts.arguments,
            parts.receivers,
            parts.capture,
            dataflow,
        )
    }
}

pub(super) struct Parts {
    pub(super) bindings: BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
    pub(super) arguments: Vec<UnitCallArgumentOwnershipContract>,
    pub(super) receivers: Vec<UnitCallReceiverOwnershipContract>,
    pub(super) capture: capture::Analysis,
}

#[test]
fn formed_history_final_gate_preserves_source_identity_and_clears_incomplete_results() {
    let a = format!("package a\n{BODY}");
    let b = format!("package b\n{BODY}");
    let fixture = Fixture::new(&[("a/a.ko", &a), ("b/b.ko", &b)]);
    let baseline = fixture.shared();
    assert!(baseline.diagnostics().is_empty());
    assert!(baseline.deferred().is_empty());
    baseline.clone().validate().unwrap();
    let mut expected = Vec::new();
    for index in 0..2 {
        for name in ["seed", "source", "delivered"] {
            expected.push(fixture.local(index, name));
        }
    }
    expected.sort();
    assert_eq!(baseline.formed_owned_locals(), expected);
    assert!(expected.windows(2).all(|pair| pair[0] < pair[1]));
    for name in ["seed", "source", "delivered"] {
        let left = fixture.local(0, name);
        let right = fixture.local(1, name);
        assert_eq!(left.symbol(), right.symbol(), "same local index fixture");
        assert_ne!(left, right, "source identity must not be deduplicated away");
    }
    for index in 0..2 {
        for name in ["seed", "source"] {
            let symbol = fixture.local(index, name);
            assert!(
                baseline.value_deliveries().iter().any(|fact| {
                    fact.kind() == UnitValueDeliveryKind::Move
                        && fact.place().is_some_and(|place| place.root() == symbol)
                }),
                "history includes actual moved source: {name}"
            );
        }
    }
    let parts = fixture.parts(&baseline);
    assert!(!parts.bindings.is_empty());
    assert_eq!(parts.arguments.len(), 4, "two real own calls per source");
    let raw = fixture.dataflow(&parts);
    assert!(raw.diagnostics.is_empty());
    assert!(raw.deferred.is_empty());
    assert_eq!(raw.formed_owned_locals, expected);
    let published = fixture.publish(parts, raw);
    assert_eq!(published.formed_owned_locals(), expected);
    assert!(published.is_compatible_with(&fixture.typed));

    // Produce a genuine same-source L0133, keeping the successful baseline inputs intact.
    let mut reason_parts = fixture.parts(&baseline);
    let item = fixture.symbol(0, "item");
    let binding = reason_parts.bindings[&item];
    assert_eq!(binding.kind(), OwnershipBindingKind::Owned);
    reason_parts.bindings.insert(
        item,
        UnitOwnershipBindingDescriptor::new(
            item,
            OwnershipBindingKind::Shared,
            binding.declaration_span(),
        ),
    );
    let reason = fixture.dataflow(&reason_parts);
    assert_eq!(reason.diagnostics.len(), 1);
    assert!(reason.deferred.is_empty());
    let diagnostic = reason.diagnostics[0].clone();
    assert_eq!(diagnostic.code().to_string(), "L0133");
    let return_item = fixture.expression(0, "item");
    assert_eq!(
        diagnostic.primary_span(),
        fixture.parsed[0]
            .ast()
            .expressions()
            .get(return_item)
            .unwrap()
            .span()
    );
    let expression =
        UnitExpressionId::new(fixture.source(1), fixture.expression(1, "identity(source)"));
    let deferred =
        UnitOwnershipDeferredFact::new(expression, OwnershipDeferredReason::MemberReceiver);

    for (has_diagnostic, has_deferred) in [(true, false), (false, true), (true, true)] {
        let parts = fixture.parts(&baseline);
        let mut raw = fixture.dataflow(&parts);
        assert!(raw.diagnostics.is_empty());
        assert!(raw.deferred.is_empty());
        assert_eq!(
            raw.formed_owned_locals, expected,
            "non-vacuous final gate input"
        );
        let diagnostics = if has_diagnostic {
            vec![diagnostic.clone()]
        } else {
            Vec::new()
        };
        let deferred = if has_deferred {
            vec![deferred]
        } else {
            Vec::new()
        };
        raw.diagnostics = diagnostics.clone();
        raw.deferred = deferred.clone();
        let product = fixture.publish(parts, raw);
        assert!(product.formed_owned_locals().is_empty());
        assert_eq!(product.diagnostics(), diagnostics);
        assert_eq!(product.deferred(), deferred);
        assert!(product.is_compatible_with(&fixture.typed));
    }

    // Natural ownership errors independently cover the upstream dataflow/shared gates.
    let erroneous = "package a\nfun identity(own item: String): String = item\nfun bad(item: String): Unit { val prefix = \"formed\"; val rejected = identity(item) }";
    let fixture = Fixture::new(&[("a/error.ko", erroneous)]);
    let shared = fixture.shared();
    assert_eq!(shared.diagnostics().len(), 1);
    assert_eq!(shared.diagnostics()[0].code().to_string(), "L0133");
    assert!(shared.deferred().is_empty());
    let call = fixture.expression(0, "identity(item)");
    let crate::parser::Expression::Call { arguments, .. } = fixture.parsed[0]
        .ast()
        .expressions()
        .get(call)
        .unwrap()
        .payload()
    else {
        panic!("real failing call");
    };
    assert_eq!(arguments.len(), 1);
    let expected_span = fixture.parsed[0]
        .ast()
        .expressions()
        .get(arguments[0].value)
        .unwrap()
        .span();
    assert_eq!(shared.diagnostics()[0].primary_span(), expected_span);
    assert_eq!(fixture.sources.slice(expected_span).unwrap(), "item");
    let parts = fixture.parts(&shared);
    let raw = fixture.dataflow(&parts);
    assert!(raw.formed_owned_locals.is_empty());
    assert_eq!(raw.diagnostics, shared.diagnostics());
    assert!(raw.deferred.is_empty());
    assert!(shared.formed_owned_locals().is_empty());
}

mod alias_range_replacement;
mod branch_local_closure;
mod callee_operand_retention;
mod iteration_local_replay;
mod read_only_environment;
mod read_only_environment_transfer;

pub(super) mod nested_list_range;

#[test]
fn ordinary_sources_do_not_increase_unit_fact_checks() {
    let a = format!("package a\n{BODY}");
    let b = format!("package b\n{BODY}");
    let checks = |texts: &[(&str, &str)]| {
        let fixture = Fixture::new(texts);
        let before = CompilationUnitTypes::fact_check_count();
        fixture.shared().validate().unwrap();
        CompilationUnitTypes::fact_check_count() - before
    };
    let single = checks(&[("a/a.ko", &a)]);
    let pair = checks(&[("a/a.ko", &a), ("b/b.ko", &b)]);
    assert!(single > 0);
    assert_eq!(
        single, pair,
        "extra sources must not rescan unit type facts"
    );
}

#[test]
fn extension_this_is_one_shared_parameter_capture_not_a_second_nominal_this() {
    use crate::ownership_checking::{LoanKind, UnitClosureCaptureSource};
    let source = "borrow fun <T> List<T>.prefix(count: Int): View<T> from this {
        val sizes = List<Int>(this.size) { i -> this.size + this.size }
        return rangeView(this, 0, count)
    }";
    for rooted in [false, true] {
        let f = Fixture::range_receiver_source("captured-extension.ko", source, rooted);
        let facts = capture::analyze(&f.inputs(), f.names.names(), f.typed.types()).unwrap();
        let [field] = facts.captures.as_slice() else {
            panic!("one receiver capture, got {:?}", facts.captures)
        };
        assert_eq!(
            field.source(),
            UnitClosureCaptureSource::Symbol(f.symbol(0, "this"))
        );
        assert_eq!(field.borrow_kind(), Some(LoanKind::Shared));
    }

    let f = Fixture::new(&[(
        "nominal.ko",
        "class Counter(val n: Int) {
        borrow fun sizes(): List<Int> = List<Int>(1) { i -> this.n + i }
    }",
    )]);
    let facts = capture::analyze(&f.inputs(), f.names.names(), f.typed.types()).unwrap();
    assert_eq!(facts.captures.len(), 1);
    assert_eq!(facts.captures[0].source(), UnitClosureCaptureSource::This);
}
