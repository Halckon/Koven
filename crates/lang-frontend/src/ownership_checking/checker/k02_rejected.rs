//! SPEC-1421：在原始拒绝文件上核对历史前端的词法清理义务，不发布 Unit 执行事实。
use super::*;
use crate::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    diagnostic::DiagnosticDetail,
    ownership_checking::{CleanupOwnerValue, DropPoint, DropTarget, IterationCleanupAction},
    parser::{FunctionBody, FunctionForm},
    type_checking::{check_types, complete_file_types, standard_environments},
};

#[path = "../../../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/rejected_witness.rs"]
mod witness;

#[test]
fn original_rejected_file_retains_one_lexical_parameter_drop() {
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("k02_cases/rejected.ko", witness::SOURCE)
        .unwrap();
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names,
    )
    .unwrap();
    let sources = snapshot.sources();
    let parsed = &snapshot.parsed_files()[0];
    let names = snapshot.validated_names().unwrap().names();
    let resolution = names.source_units()[0].resolution();
    let typed = check_types(sources, parsed, resolution, &types).unwrap();
    let complete = complete_file_types(sources, parsed, resolution, &types, &typed).unwrap();
    let published =
        super::super::check_ownership(sources, parsed, resolution, complete.types()).unwrap();
    assert!(published.deferred().is_empty());
    assert!(published.drops().is_empty() && published.cleanup_steps().is_empty());
    assert_eq!(published.diagnostics().len(), witness::REJECTIONS.len());
    for (diagnostic, (primary, prior)) in published.diagnostics().iter().zip(witness::REJECTIONS) {
        assert_eq!(diagnostic.code().to_string(), "L0131");
        assert_eq!(diagnostic.severity(), Severity::Error);
        let [DiagnosticDetail::Label(label)] = diagnostic.details() else {
            panic!("expected the first move label");
        };
        assert_eq!(label.message(), "value was moved here");
        for (span, start) in [(diagnostic.primary_span(), primary), (label.span(), prior)] {
            assert_eq!(
                (span.source_id(), span.start(), span.end()),
                (id, start, start + 1)
            );
        }
    }
    let decl = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "take")
        .unwrap();
    let node = parsed.ast().items().get(decl.root()).unwrap();
    let Item::Function {
        parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = node.payload()
    else {
        panic!("expected the original take block");
    };
    let [parameter] = parameters.as_slice() else {
        panic!("expected one parameter")
    };
    // 保留完整文件、同轮名称和类型。由历史检查器遍历所有根，带着原错误只读运行规划器。
    let mut checker = Checker::new(sources, parsed, resolution, complete.types()).unwrap();
    let live = drop_planner::capture_liveness(&checker).unwrap();
    checker.expression_live_after = live.expression_after;
    checker.statement_live_after = live.statement_after;
    let mut state = State::default();
    for &root in parsed.roots() {
        checker.check_item(root, &mut state).unwrap();
    }
    checker.reject_unmodeled_own_receivers().unwrap();
    assert_eq!(checker.diagnostics, published.diagnostics());
    assert!(checker.deferred.is_empty());
    let symbol = checker.marker_symbol(parameter.name).unwrap();
    let NameMarker::Present(origin) = parameter.name else {
        panic!("missing parameter name")
    };
    assert_eq!(sources.slice(origin).unwrap(), "h");
    assert!(
        complete
            .types()
            .parameter_bindings()
            .iter()
            .any(|binding| binding.symbol() == symbol && binding.mode() == ParameterMode::Value)
    );
    let plan = drop_planner::plan(&checker).unwrap();
    assert!(plan.deferred.is_empty());
    let [fact] = plan.drops.as_slice() else {
        panic!("missing the unique lexical drop of take's parameter")
    };
    assert_eq!(fact.target(), DropTarget::Named(symbol));
    assert_eq!(fact.point(), DropPoint::AfterStatement(*body));
    assert_eq!(fact.condition(), None);
    assert_eq!(fact.value_origin(), origin);
    assert_eq!(
        plan.cleanup_conditions.owner_value(fact.owner().unwrap()),
        Some(&CleanupOwnerValue::Parameter { symbol, origin })
    );
    assert_eq!(
        plan.cleanup_steps,
        [(fact.point(), IterationCleanupAction::Drop(*fact))]
    );
    assert!(witness::matches_take(
        sources.source_text(id).unwrap(),
        decl.name(),
        node.span(),
        parameter.span,
        fact.value_origin(),
        parsed.ast().statements().get(*body).unwrap().span(),
    ));
}
