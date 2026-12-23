//! Actual Unit route and SSA cleanup of the original native fixture.
use super::{SymbolKind, observe};
use crate::ssa::model::{EntityId, LoanKind, Operation, Origin};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    ownership_checking::prepared_resource_refine_view,
    source::SourceMap,
    type_checking::{
        UnitItemId, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

fn original_source() -> String {
    let cli = include_str!("../../../../../lang-cli/tests/project_cli/conditional_resource.rs");
    let (_, fixture) = cli
        .split_once("fn conditional_own_result_returns_ordinary_move_only_error_to_its_caller() {")
        .expect("the authoritative native N08 fixture");
    let field = |marker| {
        let (_, start) = fixture.split_once(marker).expect("authored native source");
        start.split_once("\"#;").expect("closing raw string").0
    };
    format!(
        "{}{}",
        field("let resource = r#\""),
        field("let caller = r#\"")
    )
}

#[test]
fn owned_result_temporary_borrows_refine_and_end_before_their_origin_drops() {
    let original = original_source();
    let computed = original.replacen(
        "show(work(false, false))",
        "show(work(false == true, false))",
        1,
    );
    assert_ne!(computed, original);
    // Result is a real additional rooted source; MemoryDocument does not
    // admit it. These are both supported rooted layouts, not CLI launches.
    for root in ["single", "src"] {
        check(&original, root, true);
        check(&computed, root, false);
    }
}

fn check(text: &str, root: &str, literal: bool) {
    const STD: &str = "koven-std";
    const RESULT_PATH: &str = "koven/core/result.ko";
    let mut sources = SourceMap::new();
    let source = sources.add_source("n08.ko", text).unwrap();
    let result = sources
        .add_source(
            "koven-std/koven/core/result.ko",
            include_str!("../../../../../lang-std/koven/core/result.ko"),
        )
        .unwrap();
    let user = UnitSourceDescriptor::new(root, "n08.ko", source);
    let mut descriptors = vec![user, UnitSourceDescriptor::new(STD, RESULT_PATH, result)];
    let (mut names, types) = standard_environments();
    names.authorize_builtin_source(&sources, result).unwrap();
    append_builtin_display(&mut sources, &mut descriptors, &mut names, STD).unwrap();
    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = unit.validated_names().expect("ordinary valid Unit names");
    let sources = unit.sources();
    let inputs = unit.inputs();
    let parsed = unit
        .parsed_files()
        .iter()
        .find(|file| file.source_id() == source)
        .unwrap();
    let declaration = |name| {
        let declarations: Vec<_> = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| {
                d.name() == name
                    && d.kind() == SymbolKind::Function
                    && d.name_span().source_id() == source
            })
            .collect();
        let [declaration] = declarations.as_slice() else {
            panic!("exactly one authored function {name}");
        };
        let span = parsed.ast().items().get(declaration.root()).unwrap().span();
        assert_eq!(span.source_id(), source);
        (
            declaration.id(),
            span,
            UnitItemId::new(declaration.source_unit(), declaration.root()),
        )
    };
    let (main, span, _) = declaration("main");
    let (_, _, work_item) = declaration("work");
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
        .expect("strict type admission")
        .to_owned_receipt();
    let (checked, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &types, typed, &final_types)
            .unwrap();
    assert!(special.is_none(), "fixture uses ordinary final Unit");
    let (typed, owned) = checked.into_result().expect("ordinary ownership analysis");
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    // The unchanged fixture's "work" has one real conditional-resource
    // receipt. Use the same sealed prepared capability as the native entry.
    let view = prepared_resource_refine_view(sources, &inputs, names, &types, &typed, &owned)
        .unwrap()
        .expect("the original resource caller has a verified prepared Unit receipt");
    assert!(view.when_resource().is_none());
    assert_eq!(
        view.callers().keys().copied().collect::<Vec<_>>(),
        [work_item]
    );
    let (lowered, routes) = observe(|| {
        crate::native::prepared_resource_unit_program(
            sources,
            &inputs,
            names,
            &types,
            &typed,
            &owned,
            main.into(),
        )
    });
    let (program, plan) = lowered.expect("the existing prepared Unit process path emits");
    let entry = plan.function();
    crate::ssa::verify::verify_program(&program).expect("actual emitted SSA verifies");
    let module = program.module(entry.module()).unwrap();
    let body = module.function(entry).unwrap();
    assert_eq!(body.origin, Origin::Source(span));
    let key = (body.name.clone(), span.start(), span.end());
    assert_eq!(
        module
            .functions
            .iter()
            .filter(|f| f.origin.span() == span)
            .count(),
        1,
        "actual returned entry has the unique source origin"
    );
    let completed = routes
        .iter()
        .filter_map(|(&path, instances)| instances.contains(&key).then_some(path))
        .collect::<Vec<_>>();
    if !literal {
        assert_eq!(
            completed,
            ["compatibility"],
            "computed producer is not admitted: {routes:?}"
        );
        return;
    }
    assert_eq!(
        completed,
        ["refine"],
        "original returned main must complete Refine"
    );

    let declared = |name| {
        let expected = declaration(name).1;
        let [function] = module
            .functions
            .iter()
            .filter(|function| function.origin == Origin::Source(expected))
            .collect::<Vec<_>>()[..]
        else {
            panic!("exactly one emitted instance of the source declaration {name}");
        };
        function.id()
    };
    let work = declared("work");
    let show = declared("show");
    let calls = body
        .instructions
        .iter()
        .filter(
            |call| matches!(call.operation, Operation::DirectCall { callee, .. } if callee == show),
        )
        .collect::<Vec<_>>();
    assert_eq!(
        calls.len(),
        3,
        "three actual calls to the exact consumer instance"
    );
    for (call, source) in calls.into_iter().zip([
        "work(false, false)",
        "work(true, false)",
        "work(true, true)",
    ]) {
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &call.operation
        else {
            panic!("ordinary direct consumer");
        };
        let [EntityId::Loan(loan)] = arguments.as_slice() else {
            panic!("consumer receives the actual Shared loan");
        };
        let rows = body
            .block(call.block)
            .unwrap()
            .instructions
            .iter()
            .map(|&row| body.instruction(row).unwrap())
            .collect::<Vec<_>>();
        let one = |predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
            let [index] = rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| predicate(row).then_some(index))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one matching instruction for {source}");
            };
            index
        };
        let started = one(&|row| row.results.as_slice() == [EntityId::Loan(*loan)]);
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = rows[started].operation
        else {
            panic!("actual named Shared borrow operand");
        };
        let place_at = one(&|row| row.results.as_slice() == [EntityId::Place(place)]);
        let Operation::RootPlace { owner } = rows[place_at].operation else {
            panic!("borrow is rooted in the temporary owning value");
        };
        let produced = one(&|row| row.results.as_slice() == [EntityId::Value(owner)]);
        assert!(
            matches!(rows[produced].operation, Operation::DirectCall { callee, receiver: None, .. } if callee == work)
        );
        assert_eq!(sources.slice(rows[produced].origin.span()), Ok(source));
        let invoked = one(&|row| row.id == call.id);
        let ended = one(&|row| row.operation == Operation::BorrowEnd { loan: *loan });
        let dropped = one(&|row| row.operation == Operation::Drop { owner });
        assert!(
            produced < place_at
                && place_at < started
                && started < invoked
                && invoked < ended
                && ended < dropped,
            "{source}"
        );
        assert_eq!(
            body.instructions
                .iter()
                .filter(|row| row.operation == Operation::Drop { owner })
                .count(),
            1,
            "{source}"
        );
    }
}
