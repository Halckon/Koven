//! RCB-03 actual ordinary Unit route for the original same-layout closure choice.
use super::{observe, register_standard};
use crate::{
    native::owned_unit_process_program,
    ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter, result},
        model::{
            ClosureCaptureMode, ClosureCaptureOperand, EntityId, EntityType, Function, LoanKind,
            Module, Operation, Origin, PlaceAccess, TerminatorKind,
        },
        refine_subset_tests::from_same_producer,
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names},
    name_resolution::SymbolKind,
    ownership_checking::owned_compilation_unit_view,
    source::{SourceId, SourceMap},
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

#[test]
#[ignore = "RCB-03 first actual ordinary Unit/Refine/SSA/LLVM closure-choice observation"]
fn original_result_choice_joins_exact_capture_layout_and_drops_only_the_opposite_root() {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/native_cli/result_function_payload/residual.rs"
    ))
    .split_once("const CHOICE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0;
    assert_eq!(text.len(), 448);
    let mut unresolved = Vec::new();
    for root in ["single", "src"] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("main.ko", text).unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new(root, "main.ko", source)];
        let (mut names, mut types) = standard_environments();
        register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        let names = snapshot
            .validated_names()
            .expect("exact ordinary name admission");
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let file = inputs
            .iter()
            .find(|row| row.source_id() == source)
            .unwrap()
            .parsed();
        let decl = |name| {
            let [row] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| {
                    row.name() == name
                        && row.kind() == SymbolKind::Function
                        && row.name_span().source_id() == source
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source function {name}");
            };
            (row.id(), file.ast().items().get(row.root()).unwrap().span())
        };
        let (main, main_span) = decl("main");
        let (_, make_span) = decl("make");
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        let final_types = complete_compilation_unit_types(sources, &inputs, names, &types, &raw)
            .expect("exact ordinary type admission")
            .to_owned_receipt();
        let (checked, special) =
            analyze_final_basic_unit_ownership(sources, &inputs, names, &types, raw, &final_types)
                .unwrap();
        assert!(special.is_none(), "not a special admission");
        let (typed, owned) = checked.into_result().expect("actual ownership products");
        assert!(
            owned.diagnostics().is_empty(),
            "diagnostics={:?}",
            owned.diagnostics()
        );
        let owned = owned
            .validate()
            .expect("ordinary Unit publication, not prepared authority");
        let view =
            owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned).unwrap();
        let (lowered, routes) = observe(|| owned_unit_process_program(&view, main.into()));
        println!("RCB03 {root} actual completed routes={routes:?}");
        let (mut program, plan) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "RCB03 {root} unresolved: {error:?} source={:?}",
                    error.span().map(|span| sources.slice(span))
                );
                unresolved.push(root);
                continue;
            }
        };
        verify_program(&program).expect("actual whole-program SSA");
        let _llvm = crate::llvm::render_verified_program_with_entry_plan(&program, plan)
            .expect("actual whole-program LLVM");
        let entry = plan.function();
        let module = program.module(entry.module()).unwrap();
        assert_eq!(
            module.function(entry).unwrap().origin,
            Origin::Source(main_span)
        );
        let [make] = module
            .functions
            .iter()
            .filter(|body| body.origin == Origin::Source(make_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual maker instance");
        };
        let key = (make.name.clone(), make_span.start(), make_span.end());
        assert_eq!(
            routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>(),
            ["refine"]
        );
        physical(module, make, sources, source);
        let make_id = make.id;
        rejects_extra_output(&mut program, make_id, sources, source);
    }
    assert!(
        unresolved.is_empty(),
        "actual unresolved layouts {unresolved:?}"
    );
}

fn physical(module: &Module, make: &Function, sources: &SourceMap, source: SourceId) {
    // The original maker must use the exact source-authored selector and
    // formations, not an identically spelled span in a standard source.
    let at = |origin: &Origin, text| matches!(origin, Origin::Source(span) if span.source_id() == source && sources.slice(*span) == Ok(text));
    let entry = make.block(make.entry_block().unwrap()).unwrap();
    let [
        flag @ EntityId::Loan(_),
        a @ EntityId::Value(_),
        b @ EntityId::Value(_),
    ] = entry.parameters.as_slice()
    else {
        panic!("actual Borrow Bool, own a, own b");
    };
    let same = |actual, expected| from_same_producer(make, actual, expected);
    let [read] = make.instructions.iter().filter(|row| {
        matches!(row.operation,Operation::Read{source:PlaceAccess::Loan(loan)} if same(EntityId::Loan(loan),*flag))
            && at(&row.origin, "c")
    }).collect::<Vec<_>>()[..] else { panic!("actual selector read from first formal"); };
    assert_eq!(read.block, entry.id);
    assert_eq!(
        entry.instructions.as_slice(),
        [read.id],
        "exact maker entry instructions"
    );
    assert_eq!(make.blocks.len(), 4, "exact original maker blocks");
    assert!(matches!(
        make.entity(*flag).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let [condition @ EntityId::Value(_)] = read.results.as_slice() else {
        panic!("actual Boolean selector");
    };
    let term = make.block(read.block).unwrap().terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("actual IF selector branch");
    };
    assert!(same(EntityId::Value(*actual), *condition));
    assert_ne!(when_true.target, when_false.target);
    let rows = &make.instructions;
    let mut emitted = Vec::new();
    for (arm, selected, other, authored) in [
        (when_true.target, *a, *b, "move { a.n }"),
        (when_false.target, *b, *a, "move { b.n }"),
    ] {
        let [form] = rows
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::ClosureConstruct { .. })
                    && at(&row.origin, authored)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored closure");
        };
        assert_eq!(form.block, arm, "correct physical polarity required");
        let Operation::ClosureConstruct {
            closure,
            thunk,
            ref captures,
        } = form.operation
        else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Owned(capture)] = captures.as_slice() else {
            panic!("one owned concrete capture");
        };
        assert!(same(EntityId::Value(*capture), selected));
        assert_eq!(
            make.entity(EntityId::Value(*capture)).unwrap().ty,
            make.entity(selected).unwrap().ty
        );
        let (environment, fields) = module
            .concrete_closure(closure)
            .expect("concrete same-layout environment");
        assert!(
            matches!(fields,[field] if field.mode==ClosureCaptureMode::Owned && make.entity(selected).unwrap().ty==EntityType::Value(field.ty))
        );
        let thunk_body = module.function(thunk).expect("actual thunk identity");
        assert_eq!(thunk_body.origin.span(), form.origin.span());
        let [holder @ EntityId::Value(_)] = form.results.as_slice() else {
            panic!("concrete formed holder");
        };
        assert_eq!(make.entity(*holder).unwrap().ty, EntityType::Value(closure));
        let [drop] = rows.iter().filter(|row| {
            row.block==arm && matches!(row.operation,Operation::Drop{owner} if same(EntityId::Value(owner),other))
        }).collect::<Vec<_>>()[..] else { panic!("opposite original root retired on this edge"); };
        assert!(!rows.iter().any(|row| row.block==arm && matches!(row.operation,Operation::Drop{owner} if same(EntityId::Value(owner),selected))));
        let block = make.block(arm).unwrap();
        assert_eq!(
            block.instructions.as_slice(),
            [form.id, drop.id],
            "exact authored arm formation and opposite-root drop"
        );
        let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
            panic!("actual continuing arm join");
        };
        emitted.push((arm, *holder, closure, environment, thunk, edge.target));
    }
    assert_eq!(emitted[0].2, emitted[1].2, "actual identical callable type");
    assert_eq!(
        emitted[0].3, emitted[1].3,
        "actual identical environment layout"
    );
    assert_ne!(emitted[0].4, emitted[1].4, "actual distinct source thunks");
    assert_eq!(emitted[0].5, emitted[1].5);
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row.operation, Operation::ClosureConstruct { .. }))
            .count(),
        2
    );
    let [tagged] = rows
        .iter()
        .filter(|row| {
            matches!(row.operation, Operation::TaggedConstruct { variant: 0, .. })
                && at(
                    &row.origin,
                    "Ok(if (c) { move { a.n } } else { move { b.n } })",
                )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual original Ok result construction");
    };
    let Operation::TaggedConstruct { payload, .. } = tagged.operation else {
        unreachable!()
    };
    let payload = result(make, EntityId::Value(payload)).expect("actual Ok payload producer");
    let Operation::AggregateConstruct { ref fields, .. } = payload.operation else {
        panic!("actual Ok variant aggregate")
    };
    let [callable] = fields.as_slice() else {
        panic!("one concrete callable field")
    };
    assert_eq!(
        make.entity(EntityId::Value(*callable)).unwrap().ty,
        EntityType::Value(emitted[0].2)
    );
    let (join, column) =
        parameter(make, EntityId::Value(*callable)).expect("actual common callable phi used by Ok");
    assert_eq!(join, emitted[0].5);
    assert_eq!(
        std::collections::BTreeSet::from([entry.id, when_true.target, when_false.target, join])
            .len(),
        4
    );
    let preds = incoming(make, join);
    assert_eq!(preds.len(), 2);
    for (arm, holder, ..) in emitted {
        let [(_, edge)] = preds
            .iter()
            .filter(|(actual, _)| *actual == arm)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real arm predecessor")
        };
        assert!(same(edge.arguments[column], holder));
    }
    assert_eq!(payload.block, join);
    assert_eq!(tagged.block, join);
    let join_block = make.block(join).unwrap();
    assert_eq!(
        join_block.instructions.as_slice(),
        [payload.id, tagged.id],
        "exact maker join construction"
    );
    let [returned @ EntityId::Value(_)] = tagged.results.as_slice() else {
        panic!("actual function result")
    };
    let term = join_block
        .terminator
        .as_ref()
        .expect("actual maker join return");
    assert!(
        matches!(&term.kind,TerminatorKind::Return{values} if values.len()==1 && same(EntityId::Value(values[0]),*returned))
    );
    let actual_drops=rows.iter().filter(|row|matches!(row.operation,Operation::Drop{owner} if same(EntityId::Value(owner),*a)||same(EntityId::Value(owner),*b))).count();
    assert_eq!(
        actual_drops, 2,
        "no duplicate or join-time original root Drop"
    );
}

// A valid additional observable instruction must fail the exact route oracle,
// rather than being silently ignored by the individual operand filters.
fn rejects_extra_output(
    program: &mut crate::ssa::model::Program,
    make: crate::ssa::model::FunctionId,
    sources: &SourceMap,
    source: SourceId,
) {
    let maker = program
        .module_mut(make.module())
        .unwrap()
        .function_mut(make)
        .unwrap();
    let entry = maker.entry_block().unwrap();
    let origin = maker.origin.clone();
    let term = maker.blocks[entry.index()].terminator.take().unwrap();
    maker
        .append_instruction(
            entry,
            Operation::PrintLiteral {
                bytes: b"extra\n".to_vec(),
            },
            vec![],
            origin,
        )
        .unwrap();
    maker.blocks[entry.index()].terminator = Some(term);
    verify_program(program).expect("extra output mutation remains valid SSA");
    let module = program.module(make.module()).unwrap();
    let maker = module.function(make).unwrap();
    let rejected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        physical(module, maker, sources, source)
    }))
    .expect_err("oracle must reject otherwise-valid extra output");
    let message = rejected
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| rejected.downcast_ref::<&str>().copied())
        .unwrap_or_default();
    assert!(
        message.contains("exact maker entry instructions"),
        "unrelated oracle failure: {message}"
    );
}
