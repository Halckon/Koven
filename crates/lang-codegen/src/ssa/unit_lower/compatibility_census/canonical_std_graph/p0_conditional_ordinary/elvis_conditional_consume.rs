//! New minimal representative of the requested Elvis conditional owned call.
//! The exact V1 source was not available. This diagnostic is not admission.
use super::*;
use crate::ssa::{
    model::{
        BlockId, Definition, Edge as SsaEdge, EntityType, InstructionId, SsaTypeId, SsaTypeKind,
        TerminatorKind, ValueId,
    },
    refine::route_gate_trace,
    refine_subset_tests::from_same_producer,
    unit_lower::lower_owned_unit_with_entry,
};
use lang_frontend::{
    ownership_checking::{
        UnitCallArgumentOwnershipKind, UnitValueDeliveryKind, UnitValueDeliverySource,
    },
    parser::BinaryOperator,
    type_checking::{
        BuiltinType, Copyability, ExpressionCategory, ParameterMode, UnitCallTarget, UnitTypeKind,
    },
};
use std::collections::{BTreeMap, BTreeSet};

// Not the V1 raw fixture. Explicit own Copyable n makes the existing ABI
// entry identity unambiguous; it does not change Elvis evaluation semantics.
const SOURCE: &str = r#"class R(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
fun consume(own r: R): Int {
    println("consume")
    return r.id
}
fun probe(own n: Int?, id: Int): Unit {
    val r = R(id)
    val v = n ?: consume(r)
    println("value ${v}")
    println("leaving")
}
fun main(): Unit {
    probe(5, 1)
    println("between")
    probe(null, 2)
}
"#;
// The actual native test is deliberately deferred until admission and
// physically verified conditional cleanup. Neither branch is executed here.
const EXPECTED_STDOUT: &[u8] =
    b"value 5\nleaving\ndrop 1\nbetween\nconsume\ndrop 2\nvalue 2\nleaving\n";

#[test]
#[ignore = "E2 Elvis resource-consuming fallback diagnostic only; native not run"]
fn elvis_conditional_consume_representative_single() {
    inspect(false, false);
    inspect(false, true);
}

#[test]
#[ignore = "E2 Elvis resource-consuming fallback diagnostic only; native not run"]
fn elvis_conditional_consume_representative_rooted() {
    inspect(true, false);
    inspect(true, true);
}

fn inspect(rooted: bool, negative: bool) {
    let raw = if negative {
        // Only add the illegal use after the potentially consuming merge.
        assert_eq!(SOURCE.matches("println(\"leaving\")").count(), 1);
        SOURCE.replace(
            "println(\"leaving\")",
            "println(\"leaving\")\n    consume(r)",
        )
    } else {
        SOURCE.to_owned()
    };
    let text = if rooted {
        format!("package app\n{raw}")
    } else {
        raw
    };
    let (root, path) = if rooted {
        ("src", "app/Main.ko")
    } else {
        ("single", "single.ko")
    };
    println!(
        "E2 Elvis NEW REPRESENTATIVE rooted={rooted} negative={negative} source={text:?}; expected later native stdout={:?}",
        String::from_utf8_lossy(EXPECTED_STDOUT)
    );
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, &text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut env_names, mut env_types) = standard_environments();
    register_standard(
        &mut sources,
        &mut descriptors,
        &mut env_names,
        &mut env_types,
    );
    let snapshot = analyze_unit_names(sources, descriptors, env_names).unwrap();
    let sources = snapshot.sources();
    let names = snapshot.validated_names().expect("actual ordinary names");
    let inputs = snapshot.inputs();
    let input = one(
        inputs.iter().filter(|row| row.source_id() == source),
        "actual representative input",
    );
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    assert_eq!(sources.source_text(source), Ok(text.as_str()));
    let ast = input.parsed().ast();
    let decl = |name| {
        one(
            names.names().index().declarations().iter().filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == source
                    && row.name() == name
            }),
            "actual representative declaration",
        )
    };
    let (probe, consume, main) = (decl("probe"), decl("consume"), decl("main"));
    let unit = probe.source_unit();
    assert_eq!(consume.source_unit(), unit);
    assert_eq!(main.source_unit(), unit);
    let scope = ast.items().get(probe.root()).unwrap().span();
    let consume_span = ast.items().get(consume.root()).unwrap().span();
    let main_span = ast.items().get(main.root()).unwrap().span();
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(probe.root()).unwrap().payload()
    else {
        panic!("actual probe block");
    };
    let exit = UnitDropPoint::AfterStatement(UnitStatementId::new(unit, *body));
    let expression = |spelling| {
        one(
            ast.expressions().iter().filter_map(|(id, node)| {
                (inside(scope, node.span()) && sources.slice(node.span()) == Ok(spelling))
                    .then_some((UnitExpressionId::new(unit, id), node.span()))
            }),
            "actual source expression",
        )
    };
    let (control, control_span) = expression("n ?: consume(r)");
    let (formation, formation_span) = expression("R(id)");
    let Expression::Binary {
        left,
        operator: BinaryOperator::Elvis,
        right,
        ..
    } = ast
        .expressions()
        .get(control.expression())
        .unwrap()
        .payload()
    else {
        panic!("actual Elvis");
    };
    let (left, right) = (
        UnitExpressionId::new(unit, *left),
        UnitExpressionId::new(unit, *right),
    );
    let left_span = ast.expressions().get(left.expression()).unwrap().span();
    let right_span = ast.expressions().get(right.expression()).unwrap().span();
    assert_eq!(sources.slice(left_span), Ok("n"));
    assert_eq!(sources.slice(right_span), Ok("consume(r)"));
    let Expression::Call {
        callee, arguments, ..
    } = ast.expressions().get(right.expression()).unwrap().payload()
    else {
        panic!("actual fallback call")
    };
    let [arg] = arguments.as_slice() else {
        panic!("one actual owned argument")
    };
    assert!(arg.named_prefix.is_none() && arg.mode_marker.is_none());
    let argument = UnitExpressionId::new(unit, arg.value);
    let arg_span = ast.expressions().get(arg.value).unwrap().span();
    let [callee_ref] = names
        .names()
        .references_at(unit, ast.expressions().get(*callee).unwrap().span())
    else {
        panic!("actual direct call reference");
    };
    assert_eq!(
        callee_ref.target(),
        &UnitReferenceTarget::Declaration(consume.id())
    );
    assert_eq!(callee_ref.source_unit(), unit);
    let [root_ref] = names.names().references_at(unit, arg_span) else {
        panic!("actual fallback root reference")
    };
    let UnitReferenceTarget::Symbol(resource) = root_ref.target() else {
        panic!("actual resource symbol")
    };
    let resource = *resource;
    let roster = &names.names().source_units()[unit.index()];
    let root_symbol = &roster.resolution().symbols()[resource.symbol().index()];
    let root_span = root_symbol.span();
    assert_eq!(resource.source_unit(), unit);
    assert_eq!(root_symbol.id(), resource.symbol());
    assert_eq!(root_symbol.kind(), SymbolKind::Variable);
    assert!(!root_symbol.is_synthetic() && inside(scope, root_span));
    assert_eq!(sources.slice(root_span), Ok("r"));

    let raw_types = check_compilation_unit_types(sources, &inputs, names, &env_types).unwrap();
    assert!(
        raw_types.diagnostics().is_empty(),
        "actual type diagnostics: {:?}",
        raw_types.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &env_types, &raw_types).unwrap();
    let int = raw_types.types().builtin(BuiltinType::Int).unwrap();
    let probe_signature = raw_types
        .signatures()
        .declaration(probe.id())
        .unwrap()
        .callable()
        .unwrap();
    let [n, _] = probe_signature.parameters() else {
        panic!("actual probe parameters")
    };
    let n_root = n.symbol().unwrap();
    let [n_ref] = names.names().references_at(unit, left_span) else {
        panic!("actual nullable source")
    };
    assert_eq!(n_ref.target(), &UnitReferenceTarget::Symbol(n_root));
    assert_eq!(n.mode(), ParameterMode::Value);
    assert_eq!(
        raw_types.types().get(n.ty()),
        Some(&UnitTypeKind::Nullable(int))
    );
    assert_eq!(raw_types.copyability(n.ty()), Copyability::Copyable);
    assert_eq!(raw_types.expression_type(left), Some(n.ty()));
    assert_eq!(raw_types.expression_type(control), Some(int));
    assert_eq!(raw_types.expression_type(right), Some(int));
    assert_eq!(raw_types.expression_falls_through(right), Some(true));
    let call = raw_types.call(right).unwrap();
    let [mapped] = call.arguments() else {
        panic!("one actual argument mapping")
    };
    let signature = raw_types
        .signatures()
        .declaration(consume.id())
        .unwrap()
        .callable()
        .unwrap();
    let [formal] = signature.parameters() else {
        panic!("one owned resource parameter")
    };
    let resource_ty = raw_types.symbol_type(resource).unwrap();
    assert_eq!(raw_types.is_resource_type(resource_ty), Some(true));
    assert_eq!(raw_types.copyability(resource_ty), Copyability::MoveOnly);
    assert_eq!(raw_types.expression_type(formation), Some(resource_ty));
    assert_eq!(raw_types.expression_type(argument), Some(resource_ty));
    assert_eq!(
        raw_types.expression_category(argument),
        Some(ExpressionCategory::Place)
    );
    assert_eq!(call.target(), UnitCallTarget::Declaration(consume.id()));
    assert_eq!(call.expression(), right);
    assert!(
        call.receiver().is_none() && !call.aborts() && call.instance().type_arguments().is_empty()
    );
    assert_eq!(call.return_type(), int);
    let formal_span = formal.span();
    let consume_root = formal.symbol().expect("actual owned consume formal");
    assert_eq!(consume_root.source_unit(), unit);
    assert_eq!(formal.ty(), resource_ty);
    assert_eq!(formal.mode(), ParameterMode::Value);
    assert_eq!((mapped.argument_index(), mapped.parameter_index()), (0, 0));
    assert_eq!(mapped.parameter_type(), resource_ty);
    assert_eq!(mapped.mode(), ParameterMode::Value);
    assert!(!mapped.crosses_thread());

    let (typed, ordinary) =
        analyze_basic_unit_ownership(sources, &inputs, names, &env_types, raw_types)
            .unwrap()
            .into_result()
            .expect("actual Basic ownership product");
    println!(
        "actual ordinary diagnostics={:?} deferred={:?}",
        ordinary.diagnostics(),
        ordinary.deferred()
    );
    if negative {
        let codes = ordinary
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, ["L0131"], "maybe-moved resource cannot be reused");
        assert!(ordinary.validate().is_err());
        println!("E2 Elvis actual negative L0131, CG/native not attempted");
        return;
    }
    assert!(ordinary.diagnostics().is_empty());
    let owned = if ordinary.deferred().is_empty() {
        ordinary.validate().expect("ordinary Basic ownership")
    } else {
        assert!(
            ordinary
                .deferred()
                .iter()
                .all(|row| row.expression() == control
                    && row.reason() == OwnershipDeferredReason::ResourceLifetime),
            "unexpected ordinary deferral {:?}",
            ordinary.deferred()
        );
        match check_compilation_unit_conditional_ownership(
            sources, &inputs, names, &env_types, &typed, &ordinary,
        )
        .unwrap()
        {
            Some(owned) => owned,
            None => {
                println!(
                    "E2 Elvis FE remains deferred after actual ordinary ADR-0053 retry; CG/SSA/LLVM/native NOT REACHED"
                );
                return;
            }
        }
    };
    let product = owned.ownership();
    assert!(product.diagnostics().is_empty() && product.deferred().is_empty());
    assert!(product.formed_owned_locals().contains(&resource));
    assert_eq!(product.binding_kind(resource), None);
    assert!(product.call_site_was_entered(right) && product.call_argument_completed(argument));
    assert_eq!(product.call_may_dispatch(right), Some(true));
    let contract = one(
        product.call_argument_contracts_for(right),
        "actual ownership call contract",
    );
    assert_eq!(contract.argument(), argument);
    assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::Value);
    assert_eq!(contract.parameter_index(), 0);
    assert_eq!(contract.parameter_type(), resource_ty);
    assert_eq!(contract.argument_span(), arg_span);
    assert_eq!(contract.call_span(), right_span);
    assert_eq!(contract.parameter_span(), Some(formal_span));
    let delivery = one(
        product
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == right),
        "actual resource move",
    );
    assert_eq!(delivery.argument(), argument);
    assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
    assert!(
        matches!(delivery.source(),UnitValueDeliverySource::Place(place) if place.is_root() && place.root()==resource)
    );
    assert!(!product.loans().iter().any(|row| row.call() == right));
    let conditional = product.conditional_owners();
    assert_eq!(
        conditional
            .symbols()
            .iter()
            .copied()
            .filter(|symbol| symbol.source_unit() == unit)
            .collect::<Vec<_>>(),
        [resource]
    );
    for (branch, custody) in [(0, Custody::Held), (1, Custody::Moved)] {
        let edge = Edge::Branch { control, branch };
        println!(
            "actual conditional edge={edge:?} custody={:?}",
            conditional.edge(edge)
        );
        assert_eq!(conditional.edge(edge), &[(resource, custody)]);
    }
    let drop = one(
        product
            .drops()
            .iter()
            .filter(|d| d.target() == UnitDropTarget::Named(resource)),
        "one actual lexical conditional resource drop",
    );
    assert_eq!(drop.point(), exit);
    assert_eq!(drop.value_origin(), root_span);
    assert!(conditional.drops_at(exit, resource) && !drop.is_conditional_temporary());
    println!("E2 Elvis actual FE conditional custody/lexical drop verified: {drop:?}");
    // Retiring the caller's empty conditional slot says nothing about the
    // moved resource's destruction. Authenticate the callee's own obligation.
    assert_eq!(
        product.binding_kind(consume_root),
        Some(lang_frontend::ownership_checking::OwnershipBindingKind::Owned)
    );
    let consume_drop = one(
        product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(consume_root)),
        "one actual consume formal cleanup fact",
    );
    let consume_marker = roster.resolution().symbols()[consume_root.symbol().index()].span();
    assert_eq!(consume_drop.value_origin(), consume_marker);
    assert!(inside(consume_span, consume_marker));
    assert_eq!(sources.slice(consume_marker), Ok("r"));
    let transfer = one(
        ast.expressions().iter().filter_map(|(id, node)| {
            (inside(consume_span, node.span())
                && matches!(node.payload(), Expression::Return { .. }))
            .then_some(UnitExpressionId::new(unit, id))
        }),
        "actual consume return",
    );
    assert_eq!(
        consume_drop.point(),
        UnitDropPoint::ControlTransfer(transfer)
    );
    assert!(!conditional.drops_at(consume_drop.point(), consume_root));
    println!("actual consume owned formal drop={consume_drop:?}");

    let view = owned_compilation_unit_view(sources, &inputs, names, &env_types, &typed, &owned)
        .expect("actual sealed ordinary Unit");
    let ((lowered, routes), visited) =
        route_gate_trace::observe_partial(&[scope, consume_span, main_span], || {
            observe(|| lower_owned_unit_with_entry(&view, main.id()))
        });
    println!("actual ordinary route visited={visited} completed={routes:?}");
    let (program, entry) = match lowered {
        Ok(result) => result,
        Err(error) => {
            println!(
                "E2 Elvis first actual CG rejection={error:?} source={:?}; SSA/LLVM/native NOT REACHED; diagnostic only",
                error.span.map(|s| sources.slice(s))
            );
            return;
        }
    };
    verify_program(&program).expect("actual ordinary SSA");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("actual ordinary LLVM");
    let probe_fn = source_function(&program, scope);
    let consume_fn = source_function(&program, consume_span);
    let main_fn = source_function(&program, main_span);
    assert_eq!(main_fn.id(), entry);
    for actor in [probe_fn, consume_fn, main_fn] {
        let span = actor.origin.span();
        let key = (actor.name.clone(), span.start(), span.end());
        let matches = routes
            .iter()
            .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        let actual = match matches.as_slice() {
            [] => "unclassified",
            [route] => *route,
            _ => panic!("ambiguous actual route {matches:?}"),
        };
        println!("actual actor={:?} span={span:?} route={actual}", actor.id());
    }
    let actual_calls = main_fn
        .instructions
        .iter()
        .filter(
            |row| matches!(row.operation,Operation::DirectCall{callee,..} if callee==probe_fn.id()),
        )
        .collect::<Vec<_>>();
    assert_eq!(actual_calls.len(), 2);
    for (row, text) in actual_calls.iter().zip(["probe(5, 1)", "probe(null, 2)"]) {
        assert_eq!(sources.slice(row.origin.span()), Ok(text));
    }
    let deinit_span = one(
        ast.items().iter().filter_map(|(_, node)| {
            matches!(node.payload(), Item::Deinit { .. }).then_some(node.span())
        }),
        "actual R deinit",
    );
    let module = program.module(probe_fn.id().module()).unwrap();
    let owner_ty = physical(
        module,
        probe_fn,
        consume_fn.id(),
        control_span,
        right_span,
        formation_span,
        root_span,
        deinit_span,
        expression("println(\"leaving\")").1,
    );
    assert_eq!(consume_fn.id().module(), probe_fn.id().module());
    let consume_expression = |spelling| {
        one(
            ast.expressions().iter().filter_map(|(_, node)| {
                (inside(consume_span, node.span()) && sources.slice(node.span()) == Ok(spelling))
                    .then_some(node.span())
            }),
            "exact consume expression",
        )
    };
    physical_consume(
        module,
        consume_fn,
        owner_ty,
        deinit_span,
        consume_marker,
        consume_expression("println(\"consume\")"),
        consume_expression("r.id"),
    );
    println!(
        "E2 Elvis actual SSA/LLVM and physical conditional ownership verified; native NOT RUN; diagnostic only"
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhysicalCustody {
    Original,
    Held,
    Null,
}

fn row_value(row: &Instruction) -> ValueId {
    let [EntityId::Value(value)] = row.results.as_slice() else {
        panic!("one actual value: {row:?}")
    };
    *value
}
fn propagate(f: &Function, edge: &SsaEdge, states: &mut BTreeMap<ValueId, PhysicalCustody>) {
    let old = states.clone();
    let dst = f.block(edge.target).unwrap();
    assert_eq!(dst.parameters.len(), edge.arguments.len());
    for (arg, param) in edge.arguments.iter().zip(&dst.parameters) {
        if let EntityId::Value(param) = param {
            states.remove(param);
            if let EntityId::Value(arg) = arg
                && let Some(state) = old.get(arg)
            {
                states.insert(*param, *state);
            }
        }
    }
}
fn inner_of(m: &Module, nullable: SsaTypeId) -> Option<SsaTypeId> {
    match m.type_kind(nullable)? {
        SsaTypeKind::NullableHandle { inner } | SsaTypeKind::InlineNullable { inner, .. } => {
            Some(*inner)
        }
        _ => None,
    }
}
#[allow(
    clippy::too_many_arguments,
    reason = "exact source spans and actual SSA identities"
)]
fn physical(
    m: &Module,
    f: &Function,
    consume: crate::ssa::model::FunctionId,
    control: Span,
    call_span: Span,
    formation: Span,
    root: Span,
    deinit: Span,
    leaving: Span,
) -> SsaTypeId {
    let allocation = one(
        f.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::HeapAllocate { .. })
                && row.origin == Origin::Source(formation)
        }),
        "actual local resource formation",
    );
    let Operation::HeapAllocate {
        owner: owner_ty, ..
    } = allocation.operation
    else {
        unreachable!()
    };
    let owner = row_value(allocation);
    let destructor = m.function(m.deinit(owner_ty).unwrap()).unwrap();
    assert_eq!(destructor.origin, Origin::Source(deinit));
    let [n, _] = f
        .block(f.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual two probe formals")
    };
    let EntityId::Value(n) = *n else {
        panic!("explicit own Copyable nullable entry")
    };
    let n_ty = f.entity(EntityId::Value(n)).unwrap().ty.semantic_type();
    let int = inner_of(m, n_ty).unwrap();
    assert_eq!(
        m.type_kind(int),
        Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    );
    let branch = one(
        f.blocks.iter().filter(|block| {
            block.terminator.as_ref().is_some_and(|term| {
                term.origin == Origin::Source(control)
                    && matches!(term.kind, TerminatorKind::NullableBranch { .. })
            })
        }),
        "actual source Elvis polarity",
    );
    let TerminatorKind::NullableBranch {
        owner: tested,
        when_null,
        when_non_null,
        ..
    } = &branch.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let from_n = from_same_producer(f, EntityId::Value(*tested), EntityId::Value(n))
        || matches!(f.entity(EntityId::Value(*tested)).unwrap().definition,Definition::InstructionResult{instruction,..}
            if matches!(f.instruction(instruction).unwrap().operation,Operation::Copy{source}
                if from_same_producer(f,EntityId::Value(source),EntityId::Value(n))));
    assert!(from_n, "actual nullable selector must derive from n");
    let actual_call = one(
        f.instructions.iter().filter(
            |row| matches!(row.operation,Operation::DirectCall{callee,..} if callee==consume),
        ),
        "actual fallback consume",
    );
    assert_eq!(actual_call.origin, Origin::Source(call_span));
    let fallback_result = row_value(actual_call);
    assert_eq!(
        f.entity(EntityId::Value(fallback_result)).unwrap().ty,
        EntityType::Value(int)
    );
    // Both paths must enter the same lexical cleanup, but only the null
    // path dispatches consume. Follow each real block argument independently.
    let absent = arm(
        m,
        f,
        when_null,
        owner,
        owner_ty,
        actual_call,
        root,
        leaving,
        true,
    );
    let present = arm(
        m,
        f,
        when_non_null,
        owner,
        owner_ty,
        actual_call,
        root,
        leaving,
        false,
    );
    assert_eq!(
        absent, present,
        "both actual Elvis successors meet one lexical drop"
    );
    owner_ty
}

fn physical_consume(
    m: &Module,
    f: &Function,
    owner_ty: SsaTypeId,
    deinit: Span,
    marker: Span,
    print_span: Span,
    read_span: Span,
) {
    use crate::ssa::model::LoanKind;
    let [formal @ EntityId::Value(owner)] = f
        .block(f.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("one actual exclusive owner formal, not a borrowed view");
    };
    assert_eq!(f.entity(*formal).unwrap().ty, EntityType::Value(owner_ty));
    let destructor = m
        .function(m.deinit(owner_ty).expect("actual resource destructor"))
        .unwrap();
    assert_eq!(destructor.origin, Origin::Source(deinit));

    let root = one(
        f.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::RootPlace { owner: actual }
            if from_same_producer(f,EntityId::Value(actual),*formal))
        }),
        "one actual formal root place",
    );
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("actual root place")
    };
    let begin = one(
        f.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::BorrowBegin { place: actual, kind: LoanKind::Shared }
            if from_same_producer(f,EntityId::Place(actual),EntityId::Place(*place)))
        }),
        "one actual formal field read loan",
    );
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("actual Shared field loan")
    };
    let read = one(
        f.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::HeapFieldRead { receiver, field: 0 }
            if from_same_producer(f,EntityId::Loan(receiver),EntityId::Loan(*loan)))
        }),
        "actual read of the original formal",
    );
    assert_eq!(read.origin, Origin::Source(read_span));
    let value = row_value(read);
    let int = f.entity(EntityId::Value(value)).unwrap().ty.semantic_type();
    assert_eq!(
        m.type_kind(int),
        Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    );
    assert_eq!(f.return_types.as_slice(), [int]);
    let end = one(
        f.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::BorrowEnd { loan: actual }
            if from_same_producer(f,EntityId::Loan(actual),EntityId::Loan(*loan)))
        }),
        "one actual formal field loan end",
    );
    let output = one(
        f.instructions.iter().filter(|row| {
            matches!(
                row.operation,
                Operation::PrintLiteral { .. } | Operation::PrintString { .. }
            ) && row.origin == Origin::Source(print_span)
        }),
        "one actual consume output",
    );
    match &output.operation {
        Operation::PrintLiteral { bytes } => assert_eq!(bytes, b"consume\n"),
        Operation::PrintString { value } => {
            let literal = one(
                f.instructions.iter().filter(|row| {
                    inside(print_span, row.origin.span())
                        && matches!(&row.operation, Operation::StringLiteral { bytes, .. } if bytes == b"consume")
                }),
                "actual authored consume string",
            );
            let literal = row_value(literal);
            let print_root = one(
                f.instructions.iter().filter(|row| {
                    matches!(row.operation, Operation::RootPlace { owner }
                    if from_same_producer(f, EntityId::Value(owner), EntityId::Value(literal)))
                }),
                "actual output root",
            );
            let [EntityId::Place(print_place)] = print_root.results.as_slice() else {
                panic!("actual output place");
            };
            let print_begin = one(
                f.instructions.iter().filter(|row| {
                    matches!(row.operation, Operation::BorrowBegin { place, kind: LoanKind::Shared }
                    if from_same_producer(f,EntityId::Place(place),EntityId::Place(*print_place)))
                }),
                "actual output loan",
            );
            let [print_loan @ EntityId::Loan(_)] = print_begin.results.as_slice() else {
                panic!("actual output Shared loan");
            };
            assert!(from_same_producer(f, EntityId::Loan(*value), *print_loan));
        }
        _ => unreachable!(),
    }

    // RootPlaceTake may restore the exact formal after its view closes;
    // no other same-typed resource or sibling place can satisfy the drop.
    let same_owner = |id: ValueId| {
        from_same_producer(f, EntityId::Value(id), *formal)
            || f.instructions.iter().any(|row| {
                let [value @ EntityId::Value(_)] = row.results.as_slice() else {
                    return false;
                };
                matches!(row.operation, Operation::RootPlaceTake { owner: actual, place: taken }
                    if from_same_producer(f,EntityId::Value(actual),EntityId::Value(*owner))
                        && from_same_producer(f,EntityId::Place(taken),EntityId::Place(*place)))
                    && from_same_producer(f, EntityId::Value(id), *value)
            })
    };
    let drop = one(
        f.instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::Drop { owner } if same_owner(owner))),
        "one actual resource Drop in consume",
    );
    assert_eq!(drop.origin, Origin::Source(marker));
    assert!(
        !f.instructions
            .iter()
            .any(|row| matches!(row.operation, Operation::Consume { owner } if same_owner(owner))),
        "formal must run Drop, not a Consume/no-op"
    );

    // The authored consume function is straight-line. Follow its actual
    // blocks, not instruction arena order, and require output/read/end/drop.
    let mut path = Vec::new();
    let mut seen = BTreeSet::new();
    let mut block = f.entry_block().unwrap();
    loop {
        assert!(seen.insert(block));
        let b = f.block(block).unwrap();
        path.extend(b.instructions.iter().copied());
        match &b.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => block = next.target,
            TerminatorKind::Return { values } => {
                let [returned] = values.as_slice() else {
                    panic!("actual one scalar return")
                };
                let same_read = from_same_producer(
                    f,
                    EntityId::Value(*returned),
                    EntityId::Value(value),
                ) || matches!(f.entity(EntityId::Value(*returned)).unwrap().definition, Definition::InstructionResult { instruction, .. }
                        if matches!(f.instruction(instruction).unwrap().operation, Operation::Copy { source }
                            if from_same_producer(f,EntityId::Value(source),EntityId::Value(value))));
                assert!(same_read, "return the actual resource field read");
                break;
            }
            other => panic!("unexpected consume branch: {other:?}"),
        }
    }
    let pos = |id: InstructionId| path.iter().position(|actual| *actual == id).unwrap();
    assert!(
        pos(output.id) < pos(read.id)
            && pos(begin.id) < pos(read.id)
            && pos(read.id) < pos(end.id)
            && pos(end.id) < pos(drop.id)
    );
    println!(
        "actual consume FID={:?} owner={owner:?} Drop={:?} deinit={:?}",
        f.id(),
        drop.id,
        destructor.id()
    );
}

#[allow(
    clippy::too_many_arguments,
    reason = "same bounded acyclic branch identity proof"
)]
fn arm(
    m: &Module,
    f: &Function,
    first: &SsaEdge,
    owner: ValueId,
    owner_ty: SsaTypeId,
    fallback: &Instruction,
    root: Span,
    leaving: Span,
    absent: bool,
) -> InstructionId {
    let mut states = BTreeMap::from([(owner, PhysicalCustody::Original)]);
    propagate(f, first, &mut states);
    let mut block = first.target;
    let mut seen = BTreeSet::<BlockId>::new();
    let (mut consumed, mut wrapped, mut nulled, mut left_scope) = (false, false, false, false);
    let mut retired = None;
    loop {
        assert!(seen.insert(block), "bounded representative has no loop");
        let current = f.block(block).unwrap();
        for id in &current.instructions {
            let row = f.instruction(*id).unwrap();
            if row.id == fallback.id {
                assert!(absent && !consumed && !wrapped && !nulled && !left_scope);
                let Operation::DirectCall {
                    receiver: None,
                    arguments,
                    ..
                } = &row.operation
                else {
                    panic!("ordinary direct fallback")
                };
                let [EntityId::Value(argument)] = arguments.as_slice() else {
                    panic!("exact owner")
                };
                assert_eq!(states.remove(argument), Some(PhysicalCustody::Original));
                consumed = true;
            }
            match row.operation {
                Operation::RootPlaceTake { owner, .. }
                    if states.get(&owner) == Some(&PhysicalCustody::Original) =>
                {
                    states.remove(&owner);
                    states.insert(row_value(row), PhysicalCustody::Original);
                }
                Operation::NullableWrap { nullable, owner }
                    if inner_of(m, nullable) == Some(owner_ty) =>
                {
                    assert!(!absent && !wrapped && !consumed && !nulled && !left_scope);
                    assert_eq!(states.remove(&owner), Some(PhysicalCustody::Original));
                    states.insert(row_value(row), PhysicalCustody::Held);
                    wrapped = true;
                }
                Operation::NullableNull { nullable } if inner_of(m, nullable) == Some(owner_ty) => {
                    assert!(absent && consumed && !nulled && !wrapped && !left_scope);
                    states.insert(row_value(row), PhysicalCustody::Null);
                    nulled = true;
                }
                Operation::Drop { owner } => {
                    if let Some(state) = states.remove(&owner) {
                        assert!(
                            left_scope,
                            "resource cleanup must follow the visible lexical tail"
                        );
                        assert_eq!(
                            state,
                            if absent {
                                PhysicalCustody::Null
                            } else {
                                PhysicalCustody::Held
                            }
                        );
                        assert_eq!(row.origin, Origin::Source(root));
                        assert!(retired.replace(row.id).is_none(), "one hidden owner drop");
                    }
                }
                Operation::PrintLiteral { .. } | Operation::PrintString { .. }
                    if row.origin == Origin::Source(leaving) =>
                {
                    assert!(!left_scope && retired.is_none());
                    assert_eq!((consumed, wrapped, nulled), (absent, !absent, absent));
                    left_scope = true;
                }
                _ => {}
            }
        }
        match &current.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => {
                propagate(f, next, &mut states);
                block = next.target;
            }
            TerminatorKind::Return { values } => {
                assert!(values.is_empty() && left_scope);
                assert_eq!((consumed, wrapped, nulled), (absent, !absent, absent));
                return retired.expect("actual lexical hidden owner drop");
            }
            other => panic!("unexpected original branch {other:?}"),
        }
    }
}
