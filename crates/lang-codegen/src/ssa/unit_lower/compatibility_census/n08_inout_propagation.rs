//! SPEC-1283 exact native source: existing ordinary Unit route census and
//! physical reservation activation/cleanup on the chained Result edges.
#[path = "n08_main_temporary.rs"]
mod main_temporary;

use super::{SymbolKind, lower_owned_unit_with_entry, observe};
use crate::ssa::model::{
    AbortReason, BlockId, ComparisonOperator, Edge, EntityId, EntityType, Function, FunctionId,
    Instruction, LoanKind, Module, Operation, Origin, ScalarConstant, SsaTypeKind, Terminator,
    TerminatorKind,
};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget, owned_compilation_unit_view,
    },
    parser::{Expression, Item, NameMarker},
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, ParameterMode, UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget,
        UnitExpressionId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};
use std::collections::{BTreeMap, BTreeSet};

fn original_source() -> &'static str {
    let cli = include_str!("../../../../../lang-cli/tests/native_cli/propagation_operands.rs");
    let (_, fixture) = cli
        .split_once("fn inout_method_propagation_ends_borrowed_string_args_before_drop() {")
        .expect("authoritative SPEC-1283 native fixture");
    let (_, raw) = fixture.split_once("r#\"").expect("original raw source");
    raw.split_once("\"#,").expect("raw source end").0
}

#[test]
fn original_inout_result_propagation_reports_actual_route_and_chained_exit_loans() {
    let text = original_source();
    // The original fixture needs the real Result and Display sources, not a
    // synthetic intrinsic or a differently shaped standalone reproducer.
    for root in ["single", "src"] {
        check(root, text);
    }
}

fn check(root: &str, text: &str) {
    const STD: &str = "koven-std";
    const RESULT_PATH: &str = "koven/core/result.ko";
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let result = sources
        .add_source(
            "koven-std/koven/core/result.ko",
            include_str!("../../../../../lang-std/koven/core/result.ko"),
        )
        .unwrap();
    let mut descriptors = vec![
        UnitSourceDescriptor::new(root, "main.ko", source),
        UnitSourceDescriptor::new(STD, RESULT_PATH, result),
    ];
    let (mut names, mut types) = standard_environments();
    names.authorize_builtin_source(&sources, result).unwrap();
    let text_source = sources
        .add_source(
            "koven-std/koven/text/text.ko",
            include_str!("../../../../../lang-std/koven/text/text.ko"),
        )
        .unwrap();
    types.authorize_text_source(&sources, text_source).unwrap();
    descriptors.push(UnitSourceDescriptor::new(
        STD,
        "koven/text/text.ko",
        text_source,
    ));
    append_builtin_display(&mut sources, &mut descriptors, &mut names, STD).unwrap();
    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = unit.validated_names().expect("original valid source names");
    let sources = unit.sources();
    let inputs = unit.inputs();
    let parsed = unit
        .parsed_files()
        .iter()
        .find(|parsed| parsed.source_id() == source)
        .unwrap();
    let ast = parsed.ast();
    let source_unit = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .unwrap()
        .id();
    let function_span = |name: &str| {
        let spans: Vec<_> = ast
            .items()
            .iter()
            .filter_map(|(_, item)| {
                let Item::Function {
                    name: NameMarker::Present(marker),
                    ..
                } = item.payload()
                else {
                    return None;
                };
                (sources.slice(*marker) == Ok(name)).then_some(item.span())
            })
            .collect();
        *one(&spans)
    };
    let entry = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| {
            d.kind() == SymbolKind::Function && d.source_unit() == source_unit && d.name() == "main"
        })
        .expect("original main")
        .id();
    let call = |text: &str| {
        let calls: Vec<_> = ast
            .expressions()
            .iter()
            .filter_map(|(id, expr)| {
                (matches!(expr.payload(), Expression::Call { .. })
                    && sources.slice(expr.span()) == Ok(text))
                .then_some((UnitExpressionId::new(source_unit, id), expr.span()))
            })
            .collect();
        *one(&calls)
    };
    let (record_call, record_span) = call("log.record(label(ok)?, step(x)?)");
    let (label_call, _) = call("label(ok)");
    // step(x) appears in three functions. Use the actual operand of the second
    // propagation expression selected by the original receiver call.
    let Expression::Call { arguments, .. } = ast
        .expressions()
        .get(record_call.expression())
        .unwrap()
        .payload()
    else {
        panic!("selected call");
    };
    let [first, second] = arguments.as_slice() else {
        panic!("two arguments")
    };
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
        .expect("strict original type admission")
        .to_owned_receipt();
    let (checked, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &types, typed, &final_types)
            .unwrap();
    assert!(special.is_none(), "ordinary original Unit only");
    let (typed, owned) = checked.into_result().expect("basic ownership");
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let owned = owned.validate().expect("ordinary ownership");
    let (label_target, step_target, propagation_spans) = {
        let direct_target = |call| {
            let UnitCallTarget::Declaration(target) = typed.types().call(call).unwrap().target()
            else {
                panic!("authored direct call")
            };
            target
        };
        let propagation_spans =
            [first.value, second.value].map(|id| ast.expressions().get(id).unwrap().span());
        let first = typed
            .types()
            .result_propagation(UnitExpressionId::new(source_unit, first.value))
            .unwrap();
        let second = typed
            .types()
            .result_propagation(UnitExpressionId::new(source_unit, second.value))
            .unwrap();
        assert_eq!(first.operand(), label_call);
        assert_ne!(first.operand_carrier(), first.return_carrier());
        assert_eq!(second.operand_carrier(), second.return_carrier());
        assert_eq!(first.return_carrier(), second.return_carrier());
        let result_unit = names
            .names()
            .index()
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == result)
            .unwrap()
            .id();
        for fact in [first, second] {
            for carrier in [fact.operand_carrier(), fact.return_carrier()] {
                let Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) = typed.types().types().get(carrier)
                else {
                    panic!("trusted Result nominal carrier")
                };
                assert_eq!(arguments.len(), 2);
                let decl = &names.names().index().declarations()[declaration.index()];
                assert_eq!(decl.id(), *declaration);
                assert_eq!(decl.source_unit(), result_unit);
                assert_eq!(sources.slice(decl.name_span()), Ok("Result"));
                let nominal = typed
                    .types()
                    .signatures()
                    .declaration(*declaration)
                    .unwrap()
                    .nominal()
                    .unwrap();
                let [ok, err] = nominal.enum_cases() else {
                    panic!("exact two trusted Result cases")
                };
                assert_eq!((ok.name(), ok.type_symbol()), ("Ok", fact.success_case()));
                assert_eq!((err.name(), err.type_symbol()), ("Err", fact.error_case()));
            }
        }
        (
            direct_target(label_call),
            direct_target(second.operand()),
            propagation_spans,
        )
    };
    // Member targets are source-local Symbols, not top-level declarations.
    // Authenticate the actual selected member of the instantiated Log nominal.
    let descriptor = typed
        .types()
        .call(record_call)
        .expect("original method call");
    let UnitCallTarget::Symbol(method) = descriptor.target() else {
        panic!("actual source-qualified member target")
    };
    assert_eq!(method.source_unit(), source_unit);
    let receiver_descriptor = descriptor.receiver().expect("actual hidden receiver");
    assert_eq!(receiver_descriptor.mode(), ParameterMode::Inout);
    let UnitTypeKind::Nominal {
        declaration: log,
        arguments,
    } = typed
        .types()
        .types()
        .get(receiver_descriptor.ty())
        .expect("actual receiver type")
    else {
        panic!("authored Log nominal")
    };
    assert!(arguments.is_empty());
    let log_row = &names.names().index().declarations()[log.index()];
    assert_eq!(log_row.id(), *log);
    assert_eq!(log_row.source_unit(), source_unit);
    assert_eq!(sources.slice(log_row.name_span()), Ok("Log"));
    let nominal = typed
        .types()
        .signatures()
        .declaration(*log)
        .unwrap()
        .nominal()
        .unwrap();
    let signatures: Vec<_> = nominal
        .members()
        .iter()
        .filter(|sig| sig.target() == UnitCallableTarget::Symbol(method))
        .collect();
    let method_sig = *one(&signatures);
    // Both formals use Borrow, including the unmarked Copyable Int.
    let [msg, n] = method_sig.parameters() else {
        panic!("original record signature")
    };
    let [msg_mapping, n_mapping] = descriptor.arguments() else {
        panic!("original record argument mapping")
    };
    assert_eq!(msg.name(), Some("msg"));
    assert_eq!(n.name(), Some("n"));
    for (index, (formal, mapping, builtin)) in [
        (msg, msg_mapping, BuiltinType::String),
        (n, n_mapping, BuiltinType::Int),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(
            (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode()
            ),
            (index, index, ParameterMode::Borrow)
        );
        assert_eq!(mapping.parameter_type(), formal.ty());
        assert_eq!(
            typed.types().types().get(formal.ty()),
            Some(&UnitTypeKind::Builtin(builtin))
        );
    }
    assert_eq!(
        [msg_mapping.mode(), n_mapping.mode()],
        [ParameterMode::Borrow, ParameterMode::Borrow]
    );
    let resolution = names
        .names()
        .source_units()
        .iter()
        .find(|unit| unit.source_unit() == source_unit)
        .unwrap()
        .resolution();
    let symbol = |id: lang_frontend::name_resolution::UnitSymbolId| {
        assert_eq!(id.source_unit(), source_unit);
        let rows: Vec<_> = resolution
            .symbols()
            .iter()
            .filter(|row| row.id() == id.symbol() && !row.is_synthetic())
            .collect();
        *one(&rows)
    };
    let method_symbol = symbol(method);
    assert_eq!(method_symbol.kind(), SymbolKind::Function);
    assert_eq!(sources.slice(method_symbol.span()), Ok("record"));
    assert_eq!(method_sig.name_span(), method_symbol.span());
    assert_eq!(method_sig.receiver().unwrap().mode(), ParameterMode::Inout);
    assert_eq!(
        method_sig.receiver().unwrap().declaration_span(),
        method_symbol.span()
    );
    assert!(method_sig.has_body());
    let method_items: Vec<_> = ast
        .items()
        .iter()
        .filter_map(|(_, item)| {
            let Item::Function {
                name: NameMarker::Present(marker),
                ..
            } = item.payload()
            else {
                return None;
            };
            (*marker == method_symbol.span()).then_some(item.span())
        })
        .collect();
    let method_span = *one(&method_items);
    assert_eq!(method_span, function_span("record"));

    // Anchor the FE receiver root to the original caller's named local, and
    // retain that local's actual initializer span for the physical owner check.
    let UnitCallReceiverOrigin::Expression(receiver_expression) = receiver_descriptor.origin()
    else {
        panic!("explicit receiver")
    };
    assert_eq!(receiver_expression.source_unit(), source_unit);
    let receiver_node = ast
        .expressions()
        .get(receiver_expression.expression())
        .unwrap();
    assert!(matches!(receiver_node.payload(), Expression::Name));
    assert_eq!(sources.slice(receiver_node.span()), Ok("log"));
    let references: Vec<_> = names
        .names()
        .references()
        .iter()
        .filter(|reference| {
            reference.source_unit() == source_unit && reference.span() == receiver_node.span()
        })
        .collect();
    let UnitReferenceTarget::Symbol(root_symbol) = one(&references).target() else {
        panic!("actual receiver reference symbol")
    };
    let root_row = symbol(*root_symbol);
    assert_eq!(root_row.kind(), SymbolKind::Variable);
    assert_eq!(sources.slice(root_row.span()), Ok("log"));
    let births: Vec<_> = ast
        .items()
        .iter()
        .filter_map(|(_, item)| {
            let Item::Variable {
                name: NameMarker::Present(marker),
                initializer,
                ..
            } = item.payload()
            else {
                return None;
            };
            (*marker == root_row.span())
                .then_some(ast.expressions().get(*initializer).unwrap().span())
        })
        .collect();
    let formation_span = *one(&births);
    assert_eq!(sources.slice(formation_span), Ok("Log(0)"));
    let receiver = owned
        .ownership()
        .receiver_fact(record_call)
        .expect("original receiver fact");
    assert!(receiver.is_receiver_reservation());
    assert_eq!(receiver.kind(), UnitReceiverOwnershipKind::ExclusiveLoan);
    assert_eq!(receiver.activation_point(), Some(record_call));
    assert!(
        matches!(receiver.target(), UnitReceiverOwnershipTarget::Place(place) if place.is_root() && place.root() == *root_symbol)
    );
    let view = owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
        .unwrap()
        .with_final_types(&final_types)
        .unwrap();
    let (lowered, routes) = observe(|| lower_owned_unit_with_entry(&view, entry));
    let (program, entry) = lowered.expect("actual original ordinary Unit emits");
    crate::ssa::verify::verify_program(&program).expect("original SSA verifies");
    let module = program.module(entry.module()).unwrap();
    let emitted = |name: &str| {
        let span = function_span(name);
        let functions: Vec<_> = module
            .functions
            .iter()
            .filter(|function| function.origin == Origin::Source(span))
            .collect();
        let function = *one(&functions);
        let key = (function.name.clone(), span.start(), span.end());
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        assert!(
            completed.len() <= 1,
            "ambiguous completed route: {completed:?}"
        );
        eprintln!(
            "{root}: {name}={} source={span:?} route={}",
            function.name,
            completed.first().copied().unwrap_or("unknown")
        );
        function
    };
    let main = emitted("main");
    assert_eq!(main.id(), entry);
    let single = emitted("single");
    let two = emitted("two");
    let chained = emitted("chained");
    for body in [single, two, chained] {
        assert!(main.instructions.iter().any(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == body.id())));
    }
    let record = emitted("record");
    assert_eq!(record.origin, Origin::Source(method_span));
    let label = emitted("label");
    let step = emitted("step");
    // The source-selected target is checked against the actual emitted
    // declaration item, not a mangled function-name substring.
    for (target, name, function) in [(label_target, "label", label), (step_target, "step", step)] {
        let row = &names.names().index().declarations()[target.index()];
        assert_eq!(row.id(), target);
        assert_eq!(row.source_unit(), source_unit);
        assert_eq!(sources.slice(row.name_span()), Ok(name));
        assert_eq!(function.origin, Origin::Source(function_span(name)));
    }
    let actual_calls: Vec<_> = chained.instructions.iter().filter(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == record.id())).collect();
    let actual = *one(&actual_calls);
    assert_eq!(actual.origin.span(), record_span);
    let Operation::DirectCall {
        receiver: Some(receiver),
        arguments,
        ..
    } = &actual.operation
    else {
        panic!("actual method receiver")
    };
    let entry_parameters = &record
        .block(record.entry_block().unwrap())
        .unwrap()
        .parameters;
    // Print the verified actual call and entry before checking the physical ABI.
    eprintln!(
        "{root}: original record call={actual:?} receiver ABI={:?}",
        record.receiver()
    );
    for &parameter in entry_parameters {
        let data = record.entity(parameter);
        let kind = data.and_then(|data| module.type_kind(data.ty.semantic_type()));
        eprintln!("record formal {parameter:?} data={data:?} kind={kind:?}");
    }
    for &operand in std::iter::once(receiver).chain(arguments) {
        let data = chained.entity(operand);
        let kind = data.and_then(|data| module.type_kind(data.ty.semantic_type()));
        eprintln!("record operand {operand:?} data={data:?} kind={kind:?}");
    }
    let [formal_receiver, formal_msg, formal_n] = entry_parameters.as_slice() else {
        panic!("actual record entry has receiver and two formals")
    };
    let formal_types = [formal_receiver, formal_msg, formal_n]
        .map(|id| record.entity(*id).expect("actual formal entity").ty);
    let [
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: receiver_ty,
        },
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: msg_ty,
        },
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: n_ty,
        },
    ] = formal_types
    else {
        panic!("actual Inout receiver and two Borrow formals")
    };
    assert_eq!(record.receiver(), Some(formal_types[0]));
    assert!(matches!(
        module.type_kind(receiver_ty),
        Some(SsaTypeKind::HeapOwner { .. })
    ));
    assert_eq!(module.type_kind(msg_ty), Some(&SsaTypeKind::StringOwner));
    assert_eq!(
        module.type_kind(n_ty),
        Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    );
    let [
        msg_operand @ EntityId::Loan(_),
        n_operand @ EntityId::Loan(_),
    ] = arguments.as_slice()
    else {
        panic!("actual Shared String and Shared Int operands")
    };
    let EntityId::Loan(_) = receiver else {
        panic!("actual exclusive activation")
    };
    let operand_types = [receiver, msg_operand, n_operand]
        .map(|id| chained.entity(*id).expect("actual operand entity").ty);
    assert_eq!(
        operand_types, formal_types,
        "actual call must match selected formal ABI"
    );
    let trace = paths(chained);
    check_chained_paths(
        &trace,
        actual,
        [label.id(), step.id(), record.id()],
        propagation_spans,
        formation_span,
        chained,
        module,
    );
}

fn one<T>(items: &[T]) -> &T {
    let [item] = items else {
        panic!(
            "expected exactly one source-qualified row, got {}",
            items.len()
        )
    };
    item
}

#[derive(Clone)]
struct Row<'a> {
    inst: &'a Instruction,
    aliases: BTreeMap<EntityId, EntityId>,
}

impl Row<'_> {
    fn resolve(&self, value: EntityId) -> EntityId {
        self.aliases.get(&value).copied().unwrap_or(value)
    }
}

#[derive(Clone, Debug)]
struct Decision {
    condition: EntityId,
    source: Span,
    success: bool,
}

#[derive(Clone, Default)]
struct Path<'a> {
    rows: Vec<Row<'a>>,
    decisions: Vec<Decision>,
    terminal: Option<(BlockId, &'a Terminator)>,
}

// Only the original straight-line chained caller is enumerated. Resolve each
// real edge's arguments to the actual block parameters along that path.
fn paths(function: &Function) -> Vec<Path<'_>> {
    fn visit<'a>(
        function: &'a Function,
        block: BlockId,
        aliases: BTreeMap<EntityId, EntityId>,
        mut visited: BTreeSet<BlockId>,
        mut path: Path<'a>,
        complete: &mut Vec<Path<'a>>,
    ) {
        assert!(
            visited.insert(block),
            "unexpected cycle in original chained caller"
        );
        let block = function.block(block).unwrap();
        path.rows.extend(block.instructions.iter().map(|id| Row {
            inst: function.instruction(*id).unwrap(),
            aliases: aliases.clone(),
        }));
        let mut follow = |edge: &Edge, decision: Option<Decision>| {
            let mut next = aliases.clone();
            let target = function.block(edge.target).unwrap();
            assert_eq!(target.parameters.len(), edge.arguments.len());
            for (&param, &arg) in target.parameters.iter().zip(&edge.arguments) {
                next.insert(param, aliases.get(&arg).copied().unwrap_or(arg));
            }
            let mut next_path = path.clone();
            next_path.decisions.extend(decision);
            visit(
                function,
                edge.target,
                next,
                visited.clone(),
                next_path,
                complete,
            );
        };
        let terminator = block.terminator.as_ref().unwrap();
        match &terminator.kind {
            TerminatorKind::Branch(edge) => follow(edge, None),
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                let condition = EntityId::Value(*condition);
                let condition = aliases.get(&condition).copied().unwrap_or(condition);
                for (edge, success) in [(when_true, true), (when_false, false)] {
                    follow(
                        edge,
                        Some(Decision {
                            condition,
                            source: terminator.origin.span(),
                            success,
                        }),
                    );
                }
            }
            TerminatorKind::Return { .. } | TerminatorKind::Abort => {
                path.terminal = Some((block.id, terminator));
                complete.push(path);
            }
            other => panic!("unexpected exit in the original chained caller {other:?}"),
        }
    }
    let mut result = Vec::new();
    visit(
        function,
        function.blocks[0].id,
        BTreeMap::new(),
        BTreeSet::new(),
        Path::default(),
        &mut result,
    );
    result
}

fn position(rows: &[Row<'_>], predicate: impl Fn(&Row<'_>) -> bool) -> usize {
    let matches: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| predicate(row).then_some(index))
        .collect();
    *one(&matches)
}

fn calls(rows: &[Row<'_>], callee: FunctionId) -> usize {
    rows.iter().filter(|row| matches!(row.inst.operation, Operation::DirectCall { callee: actual, .. } if actual == callee)).count()
}

fn check_chained_paths(
    paths: &[Path<'_>],
    invocation: &Instruction,
    [label, step, record]: [FunctionId; 3],
    propagation_spans: [Span; 2],
    formation_span: Span,
    function: &Function,
    module: &Module,
) {
    // The differently typed label Result must establish positive Err evidence
    // before TaggedTake. Its extra invalid-tag edge is defensive, not a valid
    // language return path. Keep it in the actual census and authenticate it.
    let aborts: Vec<_> = paths
        .iter()
        .filter(|p| matches!(p.terminal.unwrap().1.kind, TerminatorKind::Abort))
        .collect();
    for path in &aborts {
        eprintln!(
            "actual defensive exit={:?} decisions={:?}",
            path.terminal, path.decisions
        );
        for row in &path.rows {
            eprintln!("defensive row={:?}", row.inst);
        }
    }
    let defensive = *one(&aborts);
    let (_, abort) = defensive.terminal.unwrap();
    assert_eq!(abort.origin, Origin::Source(propagation_spans[0]));
    assert_eq!(
        abort.abort,
        Some(AbortReason::Text(
            "internal error: when subject matched no branch".to_owned()
        ))
    );
    assert_eq!(
        (
            calls(&defensive.rows, label),
            calls(&defensive.rows, step),
            calls(&defensive.rows, record)
        ),
        (1, 0, 0)
    );
    assert!(!defensive.rows.iter().any(|row| matches!(
        row.inst.operation,
        Operation::BorrowBegin {
            kind: LoanKind::Exclusive,
            ..
        }
    )));
    let returns: Vec<_> = paths
        .iter()
        .filter(|p| matches!(p.terminal.unwrap().1.kind, TerminatorKind::Return { .. }))
        .collect();
    assert_eq!(paths.len(), 4);
    // Distinguish the real three return paths by their actual reached calls,
    // not by assuming an ordering of SSA block IDs or branch edges.
    assert_eq!(returns.len(), 3);
    let classify = |step_count, record_count| {
        let matches: Vec<_> = returns
            .iter()
            .copied()
            .filter(|rows| {
                calls(&rows.rows, label) == 1
                    && calls(&rows.rows, step) == step_count
                    && calls(&rows.rows, record) == record_count
            })
            .collect();
        *one(&matches)
    };
    let early_label = classify(0, 0);
    let early_step = classify(1, 0);
    let success = classify(1, 1);
    // Authenticate the actual trusted Result discriminator and its variant.
    // Neither path counts nor block numbers alone prove an Err edge. In the
    // defensive edge both variants are false for the very same carrier.
    for (path, expected) in [
        (
            defensive,
            &[
                (label, propagation_spans[0], 0, false),
                (label, propagation_spans[0], 1, false),
            ][..],
        ),
        (
            early_label,
            &[
                (label, propagation_spans[0], 0, false),
                (label, propagation_spans[0], 1, true),
            ][..],
        ),
        (
            early_step,
            &[
                (label, propagation_spans[0], 0, true),
                (step, propagation_spans[1], 0, false),
            ][..],
        ),
        (
            success,
            &[
                (label, propagation_spans[0], 0, true),
                (step, propagation_spans[1], 0, true),
            ][..],
        ),
    ] {
        assert_eq!(path.decisions.len(), expected.len());
        let mut carriers = BTreeMap::new();
        for (decision, &(producer, span, variant, truth)) in path.decisions.iter().zip(expected) {
            assert_eq!((decision.source, decision.success), (span, truth));
            let compare = position(&path.rows, |row| row.inst.results == [decision.condition]);
            let Operation::Compare {
                operator: ComparisonOperator::Equal,
                left,
                right,
            } = path.rows[compare].inst.operation
            else {
                panic!("actual Result discriminator comparison")
            };
            let at = &path.rows[compare];
            let tag = at.resolve(EntityId::Value(left));
            let expected_tag = at.resolve(EntityId::Value(right));
            let tag_def = position(&path.rows, |row| row.inst.results == [tag]);
            let ok_def = position(&path.rows, |row| row.inst.results == [expected_tag]);
            assert!(matches!(
                path.rows[ok_def].inst.operation,
                Operation::Constant(ScalarConstant::Integer(actual)) if actual == variant
            ));
            let Operation::TaggedDiscriminant { owner } = path.rows[tag_def].inst.operation else {
                panic!("tested actual Result carrier")
            };
            let owner = path.rows[tag_def].resolve(EntityId::Value(owner));
            if let Some(previous) = carriers.insert(producer, owner) {
                assert_eq!(
                    previous, owner,
                    "both variant checks must test the same actual carrier"
                );
            }
            let EntityType::Value(ty) = function.entity(owner).unwrap().ty else {
                panic!("actual carrier value")
            };
            assert!(
                matches!(module.type_kind(ty), Some(SsaTypeKind::TaggedUnion { variants, .. }) if variants.len() == 2)
            );
            let producer_at = position(&path.rows, |row| row.inst.results == [owner]);
            assert!(
                matches!(path.rows[producer_at].inst.operation, Operation::DirectCall { callee, .. } if callee == producer)
            );
            assert!(producer_at < tag_def && tag_def < compare && ok_def < compare);
        }
    }
    let early_label = early_label.rows.as_slice();
    let early_step = early_step.rows.as_slice();
    let success = success.rows.as_slice();
    let invoked = position(success, |row| row.inst.id == invocation.id);
    let Operation::DirectCall {
        receiver: Some(exclusive),
        arguments,
        ..
    } = &invocation.operation
    else {
        unreachable!()
    };
    let exclusive = success[invoked].resolve(*exclusive);
    let shared = success[invoked].resolve(arguments[0]);
    let shared_int = success[invoked].resolve(arguments[1]);
    let begin = |loan| position(success, |row| row.inst.results == [loan]);
    let owner_of = |at: usize, kind| {
        let Operation::BorrowBegin {
            place,
            kind: actual,
        } = success[at].inst.operation
        else {
            panic!("actual loan begin")
        };
        assert_eq!(actual, kind);
        let place = success[at].resolve(EntityId::Place(place));
        let place_at = position(success, |row| row.inst.results == [place]);
        let Operation::RootPlace { owner } = success[place_at].inst.operation else {
            panic!("actual root place")
        };
        success[place_at].resolve(EntityId::Value(owner))
    };
    let activation = begin(exclusive);
    let shared_begin = begin(shared);
    let shared_int_begin = begin(shared_int);
    assert!(matches!(
        success[shared_int_begin].inst.operation,
        Operation::BorrowBegin {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let outer = owner_of(activation, LoanKind::Exclusive);
    let argument_owner = owner_of(shared_begin, LoanKind::Shared);
    assert_ne!(outer, argument_owner);
    let formation = position(success, |row| row.inst.results == [outer]);
    assert!(matches!(
        success[formation].inst.operation,
        Operation::HeapAllocate { .. }
    ));
    assert_eq!(success[formation].inst.origin.span(), formation_span);
    let label_at = position(
        success,
        |row| matches!(row.inst.operation, Operation::DirectCall { callee, .. } if callee == label),
    );
    let step_at = position(
        success,
        |row| matches!(row.inst.operation, Operation::DirectCall { callee, .. } if callee == step),
    );
    assert!(
        formation < label_at
            && label_at < shared_begin
            && shared_begin < step_at
            && step_at < activation
            && activation < invoked
    );
    assert!(step_at < shared_int_begin && shared_int_begin < invoked);
    let end = |rows: &[Row<'_>], loan| {
        position(
            rows,
            |row| matches!(row.inst.operation, Operation::BorrowEnd { loan: actual } if row.resolve(EntityId::Loan(actual))==loan),
        )
    };
    let drop_at = |rows: &[Row<'_>], owner| {
        position(
            rows,
            |row| matches!(row.inst.operation, Operation::Drop { owner: actual } if row.resolve(EntityId::Value(actual))==owner),
        )
    };
    let success_outer_drop = drop_at(success, outer);
    let success_arg_drop = drop_at(success, argument_owner);
    assert!(invoked < end(success, exclusive) && end(success, exclusive) < success_outer_drop);
    assert!(invoked < end(success, shared_int));
    assert!(
        invoked < end(success, shared)
            && end(success, shared) < success_arg_drop
            && success_arg_drop < success_outer_drop
    );
    for rows in [early_label, early_step] {
        assert!(
            !rows.iter().any(|row| matches!(
                row.inst.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Exclusive,
                    ..
                }
            )),
            "early Err must not activate reserved receiver"
        );
        assert!(rows.iter().any(|row| row.inst.results == [outer]
            && matches!(row.inst.operation, Operation::HeapAllocate { .. })
            && row.inst.origin.span() == formation_span));
        drop_at(rows, outer);
        assert!(
            !rows.iter().any(|row| row.inst.results.contains(&shared_int)
                || matches!(row.inst.operation, Operation::BorrowEnd { loan: actual }
                if row.resolve(EntityId::Loan(actual)) == shared_int)),
            "early Err must not form or end the successful Int argument loan"
        );
    }
    // The first Err has no String payload to lend. The later Err must end
    // the real same-prefix Shared loan before dropping its temporary and Log.
    assert!(
        !early_label
            .iter()
            .any(|row| row.inst.results == [shared] || row.inst.results == [argument_owner])
    );
    let fail_begin = position(early_step, |row| row.inst.results == [shared]);
    let fail_end = end(early_step, shared);
    let fail_arg_drop = drop_at(early_step, argument_owner);
    let fail_outer_drop = drop_at(early_step, outer);
    assert!(fail_begin < fail_end && fail_end < fail_arg_drop && fail_arg_drop < fail_outer_drop);
    eprintln!(
        "physical chained paths: label Err (no activation), step Err (same Shared end before drops), success (activation/call/end before drops)"
    );
}
