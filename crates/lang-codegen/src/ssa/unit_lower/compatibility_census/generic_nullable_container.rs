//! Original SPEC-0276 nullable Int body and container layout, on ordinary Unit.
use super::{Counts, observe};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter, result},
    model::{
        BlockId, EntityId, EntityType, Function, Instruction, Operation, Origin, ScalarConstant,
        SequentialContainerKind, SsaTypeKind, TerminatorKind,
    },
    unit_lower::lower_scalar_unit_with_entry,
    unit_lower_test_support::{analyze, declaration, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{DeclarationId, SourceUnitInput},
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, UnitCallTarget, UnitTypeKind, standard_environments,
    },
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "generic_nullable_container/type_modes.rs"]
mod type_modes;

fn original(container: &str, constructor: &str) -> (String, &'static str) {
    let old = include_str!("../../../native/unit_generic_container_tests.rs")
        .split_once(
            "fn unit_generic_body_native_nullable_int_keeps_presence_with_container_layout() {",
        )
        .unwrap()
        .1;
    let raw = old.split_once("r#\"").unwrap().1;
    let (provider, remaining) = raw.split_once("\"#").unwrap();
    let provider = provider
        .replace("{{", "{")
        .replace("}}", "}")
        .replace("{container}", container)
        .replace("{constructor}", constructor);
    let consumer = remaining
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#")
        .unwrap()
        .0;
    (provider, consumer)
}

fn exact_route(function: &Function, routes: &Counts, case: &str) -> bool {
    let span = function.origin.span();
    let key = (function.name.clone(), span.start(), span.end());
    let found = routes
        .iter()
        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
        .collect::<Vec<_>>();
    let [route] = found.as_slice() else {
        panic!("{case}: one actual route for {key:?}: {found:?}")
    };
    println!(
        "generic-nullable-container {case}: {route} {:?} {span:?}",
        function.id()
    );
    *route == "refine"
}

fn one<T>(items: impl Iterator<Item = T>, label: &str) -> T {
    let mut items = items;
    let item = items
        .next()
        .unwrap_or_else(|| panic!("{label}: missing actual row"));
    assert!(items.next().is_none(), "{label}: ambiguous actual rows");
    item
}

fn value(row: &Instruction) -> EntityId {
    let [id @ EntityId::Value(_)] = row.results.as_slice() else {
        panic!("actual scalar/owner result: {row:?}")
    };
    *id
}

fn within(sources: &SourceMap, scope: Span, spelling: &str, origin: &Origin) -> bool {
    let text = sources.slice(scope).unwrap();
    assert_eq!(text.matches(spelling).count(), 1, "{spelling}");
    let start = scope.start() + text.find(spelling).unwrap();
    let Origin::Source(span) = origin else {
        return false;
    };
    span.source_id() == scope.source_id()
        && span.start() >= start
        && span.end() <= start + spelling.len()
}

// Follow only actual SSA edge transports (all predecessors), never a same-type
// name match. The loop-free fixture must have a unique physical origin.
fn rooted(function: &Function, current: EntityId, expected: EntityId) -> bool {
    fn walk(
        function: &Function,
        current: EntityId,
        expected: EntityId,
        stack: &mut BTreeSet<EntityId>,
    ) -> bool {
        if current == expected {
            return true;
        }
        if !stack.insert(current) {
            return false;
        }
        let ok = parameter(function, current).is_some_and(|(block, slot)| {
            let edges = incoming(function, block);
            !edges.is_empty()
                && edges.iter().all(|(_, edge)| {
                    edge.arguments
                        .get(slot)
                        .is_some_and(|&arg| walk(function, arg, expected, stack))
                })
        });
        stack.remove(&current);
        ok
    }
    walk(function, current, expected, &mut BTreeSet::new())
}

fn probe_container_receiver(function: &Function, receiver: EntityId, owner: EntityId) {
    if rooted(function, receiver, owner) {
        return;
    }
    // Refine may pass an actual short Shared loan, not a raw value, to size.
    let loan = one(
        function.instructions.iter().filter(|row| {
            matches!(
                row.operation,
                Operation::BorrowBegin {
                    kind: crate::ssa::model::LoanKind::Shared,
                    ..
                }
            ) && row.results.iter().any(|&r| rooted(function, receiver, r))
        }),
        "actual container Shared loan",
    );
    let Operation::BorrowBegin { place, .. } = loan.operation else {
        unreachable!()
    };
    let root = one(
        function.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::RootPlace { .. })
                && row
                    .results
                    .iter()
                    .any(|&r| rooted(function, EntityId::Place(place), r))
        }),
        "actual container root place",
    );
    let Operation::RootPlace { owner: root_owner } = root.operation else {
        unreachable!()
    };
    assert!(rooted(function, EntityId::Value(root_owner), owner));
}

// Evaluate only the fixture's *existing* presence-test CFG. The two Boolean
// inputs are hypothetical absence of each authenticated nullable producer,
// not test replacements for the authored constructors. Varying both checks
// the truth table on actual CFG edges instead of accepting a folded constant.
fn presence_path(
    function: &Function,
    absent: EntityId,
    present: EntityId,
    absence: [bool; 2],
    length: EntityId,
    error_block: BlockId,
) -> bool {
    presence_trace(function, absent, present, absence, length, error_block).0
}

fn presence_trace(
    function: &Function,
    absent: EntityId,
    present: EntityId,
    absence: [bool; 2],
    length: EntityId,
    error_block: BlockId,
) -> (bool, Vec<BlockId>) {
    fn is_null(
        slot: EntityId,
        roots: [EntityId; 2],
        absence: [bool; 2],
        incoming: &BTreeMap<EntityId, EntityId>,
        depth: usize,
    ) -> bool {
        assert!(depth < 64, "bounded acyclic fixture");
        if slot == roots[0] {
            return absence[0];
        }
        if slot == roots[1] {
            return absence[1];
        }
        let arg = incoming
            .get(&slot)
            .expect("nullable test must use actual authored nullable producer/edge");
        is_null(*arg, roots, absence, incoming, depth + 1)
    }

    fn boolean(
        function: &Function,
        slot: EntityId,
        roots: [EntityId; 2],
        absence: [bool; 2],
        incoming: &BTreeMap<EntityId, EntityId>,
        depth: usize,
    ) -> bool {
        assert!(depth < 64, "bounded acyclic fixture");
        if let Some(&arg) = incoming.get(&slot) {
            return boolean(function, arg, roots, absence, incoming, depth + 1);
        }
        let row = result(function, slot).expect("actual condition producer");
        match row.operation {
            Operation::NullableIsNull { owner } => {
                is_null(EntityId::Value(owner), roots, absence, incoming, depth + 1)
            }
            Operation::BooleanNot { operand } => !boolean(
                function,
                EntityId::Value(operand),
                roots,
                absence,
                incoming,
                depth + 1,
            ),
            Operation::Constant(ScalarConstant::Boolean(v)) => v,
            ref op => panic!("unrecognized physical presence predicate: {op:?}"),
        }
    }

    let roots = [absent, present];
    let mut actual = function.entry_block().unwrap();
    let mut transports = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let mut path = Vec::new();
    loop {
        assert!(visited.insert(actual), "loop-free authored guard");
        path.push(actual);
        let block = function.block(actual).unwrap();
        let term = block.terminator.as_ref().unwrap();
        let edge = match &term.kind {
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if boolean(
                    function,
                    EntityId::Value(*condition),
                    roots,
                    absence,
                    &transports,
                    0,
                ) {
                    when_true
                } else {
                    when_false
                }
            }
            TerminatorKind::NullableBranch {
                owner,
                when_null,
                when_non_null,
                ..
            } => {
                if is_null(EntityId::Value(*owner), roots, absence, &transports, 0) {
                    when_null
                } else {
                    when_non_null
                }
            }
            TerminatorKind::Abort => {
                assert_eq!(
                    actual, error_block,
                    "the authored error, not arbitrary failure"
                );
                return (true, path);
            }
            TerminatorKind::Return { values } => {
                let [v] = values.as_slice() else {
                    panic!("actual Int return")
                };
                assert!(rooted(function, EntityId::Value(*v), length));
                return (false, path);
            }
            other => panic!("unexpected guard terminator: {other:?}"),
        };
        let target = function.block(edge.target).unwrap();
        // The final synthetic non-null proof parameter, if present, is not
        // an ordinary edge argument. No predicate depends on that proof.
        let view = match &term.kind {
            TerminatorKind::NullableBranch {
                when_non_null,
                view,
                ..
            } if std::ptr::eq(edge, when_non_null) => Some(EntityId::Loan(*view)),
            _ => None,
        };
        assert_eq!(
            target.parameters.len(),
            edge.arguments.len() + usize::from(view.is_some())
        );
        if let Some(view) = view {
            assert_eq!(target.parameters.last(), Some(&view));
            assert!(!edge.arguments.contains(&view));
        }
        for (&parameter, &argument) in target.parameters.iter().zip(&edge.arguments) {
            assert_eq!(
                function.entity(parameter).unwrap().ty,
                function.entity(argument).unwrap().ty
            );
        }
        transports.extend(
            target
                .parameters
                .iter()
                .copied()
                .zip(edge.arguments.iter().copied()),
        );
        actual = target.id;
    }
}

#[test]
fn original_generic_nullable_int_containers_keep_actual_presence_and_layout() {
    let mut all_refine = true;
    for (container, constructor, kind, ssa_kind) in [
        (
            "Array",
            "arrayOf",
            IntrinsicTypeConstructor::Array,
            SequentialContainerKind::Array,
        ),
        (
            "List",
            "listOf",
            IntrinsicTypeConstructor::List,
            SequentialContainerKind::List,
        ),
        (
            "MutableList",
            "mutableListOf",
            IntrinsicTypeConstructor::MutableList,
            SequentialContainerKind::MutableList,
        ),
    ] {
        let (p, q) = original(container, constructor);
        let mut sources = SourceMap::new();
        let (p_src, provider) = parsed(&mut sources, "p/provider.ko", &p);
        let (q_src, consumer) = parsed(&mut sources, "q/consumer.ko", q);
        let inputs = [
            SourceUnitInput::new("root", "p/provider.ko", p_src, &provider),
            SourceUnitInput::new("root", "q/consumer.ko", q_src, &consumer),
        ];
        assert_eq!(sources.source_text(p_src), Ok(p.as_str()));
        assert_eq!(sources.source_text(q_src), Ok(q));
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "q", "entry");
        let nullable = declaration(&names, "p", "nullable");
        let span = |id: DeclarationId, file: &lang_frontend::parser::ParsedFile| {
            let row = &names.names().index().declarations()[id.index()];
            assert_eq!(row.id(), id);
            assert_eq!(row.name_span().source_id(), file.source_id());
            file.ast().items().get(row.root()).unwrap().span()
        };
        let p_span = span(nullable, &provider);
        let q_span = span(entry, &consumer);
        let arena = typed.types().types();
        let int = arena.builtin(BuiltinType::Int).unwrap();
        assert!(arena.find(&UnitTypeKind::Nullable(int)).is_some());
        assert!(
            arena
                .find(&UnitTypeKind::Intrinsic {
                    constructor: kind,
                    arguments: vec![int]
                })
                .is_some()
        );
        let arena_len = arena.len();
        let typed_call = one(
            typed
                .types()
                .calls()
                .iter()
                .filter(|row| row.target() == UnitCallTarget::Declaration(nullable)),
            "actual generic specialization",
        );
        assert_eq!(typed_call.instance().type_arguments(), &[int]);
        let entry_decl = &names.names().index().declarations()[entry.index()];
        assert_eq!(
            typed_call.expression().source_unit(),
            entry_decl.source_unit()
        );
        let authored_call = consumer
            .ast()
            .expressions()
            .get(typed_call.expression().expression())
            .unwrap();
        assert_eq!(
            sources.slice(authored_call.span()),
            Ok("p.nullable<Int>(1)")
        );
        let (lowered, routes) = observe(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        });
        let (program, id) = lowered.unwrap_or_else(|e| {
            panic!("{container}: real ordinary lowering {e:?}, completed {routes:?}")
        });
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, id).unwrap();
        assert_eq!(typed.types().types().len(), arena_len);
        let module = program.module(id.module()).unwrap();
        let caller = module.function(id).unwrap();
        assert_eq!(caller.origin, Origin::Source(q_span));
        let worker = one(
            module
                .functions
                .iter()
                .filter(|row| row.origin == Origin::Source(p_span)),
            "one concrete source-qualified nullable<Int> instance",
        );
        all_refine &= exact_route(caller, &routes, container);
        all_refine &= exact_route(worker, &routes, container);
        let [formal @ EntityId::Value(_)] = worker
            .block(worker.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("actual own Int formal")
        };
        let int_ssa = worker.entity(*formal).unwrap().ty.semantic_type();
        assert_eq!(
            module.type_kind(int_ssa),
            Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        );
        let call = one(caller.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == worker.id())), "actual dispatch to specialization");
        assert!(within(&sources, q_span, "p.nullable<Int>(1)", &call.origin));
        let Operation::DirectCall {
            receiver,
            arguments,
            ..
        } = &call.operation
        else {
            unreachable!()
        };
        assert!(receiver.is_none());
        let [arg] = arguments.as_slice() else {
            panic!("actual Int argument")
        };
        let seed = one(
            caller.instructions.iter().filter(|row| {
                row.operation == Operation::Constant(ScalarConstant::Integer(1))
                    && within(&sources, q_span, "p.nullable<Int>(1)", &row.origin)
            }),
            "actual original literal argument",
        );
        assert!(rooted(caller, *arg, value(seed)));
        assert_eq!(caller.entity(*arg).unwrap().ty, EntityType::Value(int_ssa));

        let absent_row = one(
            worker.instructions.iter().filter(|row| {
                matches!(row.operation, Operation::NullableNull { .. })
                    && within(&sources, p_span, "val absent: T? = null", &row.origin)
            }),
            "actual absent initializer",
        );
        let wrap = one(
            worker.instructions.iter().filter(|row| {
                matches!(row.operation, Operation::NullableWrap { .. })
                    && within(&sources, p_span, "val present: T? = x", &row.origin)
            }),
            "actual present initializer",
        );
        let Operation::NullableNull {
            nullable: absent_ty,
        } = absent_row.operation
        else {
            unreachable!()
        };
        let Operation::NullableWrap {
            nullable: present_ty,
            owner,
        } = wrap.operation
        else {
            unreachable!()
        };
        assert_eq!(absent_ty, present_ty);
        assert_eq!(
            module.type_kind(absent_ty),
            Some(&SsaTypeKind::InlineNullable {
                inner: int_ssa,
                niche: false
            })
        );
        assert!(rooted(worker, EntityId::Value(owner), *formal));
        let absent = value(absent_row);
        let present = value(wrap);
        assert_ne!(absent, present);
        let construct = one(
            worker
                .instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::ContainerConstruct { .. })),
            "actual empty container construction",
        );
        assert!(within(
            &sources,
            p_span,
            &format!("{constructor}()"),
            &construct.origin
        ));
        let Operation::ContainerConstruct {
            container: container_ty,
            elements,
        } = &construct.operation
        else {
            unreachable!()
        };
        assert!(elements.is_empty());
        assert_eq!(
            module.type_kind(*container_ty),
            Some(&SsaTypeKind::SequentialContainer {
                kind: ssa_kind,
                element: int_ssa
            })
        );
        let length = one(
            worker
                .instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::ContainerLength { .. })),
            "actual size operation",
        );
        assert!(within(&sources, p_span, "empty.size", &length.origin));
        let Operation::ContainerLength { owner: receiver } = length.operation else {
            unreachable!()
        };
        probe_container_receiver(worker, receiver, value(construct));
        let error = one(
            worker.blocks.iter().filter(|block| {
                block
                    .terminator
                    .as_ref()
                    .is_some_and(|term| matches!(term.kind, TerminatorKind::Abort))
            }),
            "authored error block",
        );
        assert!(within(
            &sources,
            p_span,
            "error(\"nullable presence mismatch\")",
            &error.terminator.as_ref().unwrap().origin
        ));

        // Authenticated actual initializers: absent null, present wraps formal.
        // Other abstract columns test both condition inputs and actual polarity.
        for (absence, aborts) in [
            ([true, false], false),
            ([false, false], true),
            ([true, true], true),
            ([false, true], true),
        ] {
            assert_eq!(
                presence_path(worker, absent, present, absence, value(length), error.id),
                aborts,
                "{container}: real condition path for null columns {absence:?}"
            );
        }
    }
    assert!(
        all_refine,
        "all six original authored functions must complete ordinary Refine"
    );
}
