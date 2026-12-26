//! Focused original canonical-graph guard route and ownership control.
use super::{Counts, ObserveOptions, Program, SourceId, SourceMap, key, observe_case};
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

#[test]
fn canonical_net_scalar_guard_string_return_gate() {
    // One exact original reaches both actual standard-source workers. Keep
    // the same canonical registry and ordinary lowering in both graph layouts.
    let relative = "probes/z42_net_listener_loopback.ko";
    let original =
        include_str!("../../../../../../../conformance/probes/z42_net_listener_loopback.ko");
    let project = format!("package app\n{original}");
    for (layout, root, path, text) in [
        (
            "single-like graph",
            "single",
            "z42_net_listener_loopback.ko",
            original,
        ),
        (
            "Project-like source/graph",
            "src",
            "app/main.ko",
            project.as_str(),
        ),
    ] {
        assert_eq!(
            // The exact guards observed in the original verified graph.
            // Missing actual trace or a completed non-Refine route fails the
            // strict original oracle; no force or second admission pass.
            crate::ssa::refine::route_gate_trace::observe(
                &[
                    ("koven/net/net.ko", 16257, 16414),
                    ("koven/net/net.ko", 16416, 16640),
                ],
                || {
                    observe_case(
                        relative,
                        layout,
                        root,
                        path,
                        text,
                        ObserveOptions {
                            negative: false,
                            require_net_guards: true,
                            strict_text_forwarding: false,
                        },
                    )
                },
            ),
            "ssa-llvm-verified"
        );
    }
    // A returned owned expression must still obey ordinary FE ownership.
    // This is intentionally not a plain literal-return shape.
    let wrong = r#"fun consume(own text: String): Unit {}
fun guard(flag: Boolean, own text: String): String {
    if (flag) { consume(text); return text }
    return ""
}
"#;
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    for rooted in [false, true] {
        let result = if rooted {
            UnitSource::analyze_rooted("guard-negative.ko", wrong)
        } else {
            UnitSource::analyze("guard-negative.ko", wrong)
        };
        let Err(rejected) = result else {
            panic!("a moved String must not be returned");
        };
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(_, d)| d.code().to_string() == "L0131"),
            "{:?}",
            rejected.report.diagnostics
        );
    }
}

pub(super) fn assert_net_guard_routes(
    sources: &SourceMap,
    program: &Program,
    registry: &[(SourceId, String)],
    completed: &Counts,
) {
    let [net] = registry
        .iter()
        .filter(|(_, path)| path == "koven/net/net.ko")
        .collect::<Vec<_>>()[..]
    else {
        panic!("one canonical Net source");
    };
    let functions: Vec<_> = program.modules.iter().flat_map(|m| &m.functions).collect();
    use crate::ssa::model::{EntityId, EntityType, LoanKind, Operation, PlaceAccess, SsaTypeKind};
    for (prefix, widths) in [
        (
            "private fun netUnscopedRejection(s0: UShort): String {",
            &[16u16][..],
        ),
        (
            "private fun netScopedRejection(s0: UShort, scope: UInt): String {",
            &[16u16, 32][..],
        ),
    ] {
        let [function] = functions
            .iter()
            .filter(|f| {
                let span = f.origin.span();
                span.source_id() == net.0
                    && sources
                        .slice(span)
                        .is_ok_and(|text| text.starts_with(prefix))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual canonical guard: {prefix}");
        };
        let identity = key(function);
        assert_eq!(functions.iter().filter(|f| key(f) == identity).count(), 1);
        let routes: Vec<_> = completed
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
            .collect();
        assert_eq!(
            routes,
            ["refine"],
            "actual ordinary Refine for {identity:?}"
        );
        let module = program.module(function.id().module()).unwrap();
        let entry = function.block(function.entry_block().unwrap()).unwrap();
        assert_eq!(entry.parameters.len(), widths.len());
        println!(
            "net-scalar-guard-route source={:?} identity={identity:?} route={routes:?} entry={:?} instructions={:?}",
            net.0, entry.parameters, function.instructions
        );
        for (entity, &bits) in entry.parameters.iter().zip(widths) {
            let EntityId::Loan(parent) = *entity else {
                panic!("unmarked scalar formal must have the Shared loan ABI");
            };
            assert!(matches!(function.entity(*entity).unwrap().ty,
                EntityType::Loan { kind: LoanKind::Shared, target }
                    if module.type_kind(target) == Some(&SsaTypeKind::Integer { bits, signed: false })));
            if widths.len() == 2 && bits == 16 {
                assert_scoped_guard_transport(sources, module, function);
            } else {
                assert!(
                    function
                        .instructions
                        .iter()
                        .any(|row| match &row.operation {
                            Operation::Read {
                                source: PlaceAccess::Loan(loan),
                            } => *loan == parent,
                            Operation::SharedReborrow { source } => *source == parent,
                            Operation::DirectCall { arguments, .. } => arguments.contains(entity),
                            _ => false,
                        }),
                    "actual input must be read or lent by the guard"
                );
            }
            assert!(
                !function
                    .instructions
                    .iter()
                    .any(|row| row.operation == Operation::BorrowEnd { loan: parent })
            );
        }
    }
}

// Run the exact original source twice without the strict desired-route
// assertion, so a failed migration cannot hide the second layout's evidence.
#[test]
#[ignore = "focused actual Net inner-gate diagnostics (SSA and LLVM only)"]
fn canonical_net_original_reports_both_layouts_visited_inner_gates() {
    let relative = "probes/z42_net_listener_loopback.ko";
    let original =
        include_str!("../../../../../../../conformance/probes/z42_net_listener_loopback.ko");
    let project = format!("package app\n{original}");
    for (layout, root, path, text) in [
        (
            "single-like graph",
            "single",
            "z42_net_listener_loopback.ko",
            original,
        ),
        (
            "Project-like source/graph",
            "src",
            "app/main.ko",
            project.as_str(),
        ),
    ] {
        println!("net-guard-inner-layout {relative} {layout}");
        assert_eq!(
            crate::ssa::refine::net_guard_inner_trace::observe(|| {
                crate::ssa::refine::route_gate_trace::observe(
                    &[
                        ("koven/net/net.ko", 16257, 16414),
                        ("koven/net/net.ko", 16416, 16640),
                    ],
                    || {
                        observe_case(
                            relative,
                            layout,
                            root,
                            path,
                            text,
                            ObserveOptions {
                                negative: false,
                                require_net_guards: false,
                                strict_text_forwarding: false,
                            },
                        )
                    },
                )
            }),
            "ssa-llvm-verified"
        );
    }
}

// The two-input original first tests scope, returns on zero, and only on its
// real false successor lends s0 to the second guard. Do not equate same-type
// loans or infer a route from a rendered name.
fn assert_scoped_guard_transport(
    sources: &SourceMap,
    module: &crate::ssa::model::Module,
    function: &crate::ssa::model::Function,
) {
    use crate::ssa::model::{
        ComparisonOperator, Definition, EntityId, Operation, PlaceAccess, ScalarConstant,
        TerminatorKind,
    };
    let entry = function.block(function.entry_block().unwrap()).unwrap();
    let [EntityId::Loan(s0), EntityId::Loan(scope)] = entry.parameters.as_slice() else {
        panic!("two actual incoming Shared formals");
    };
    println!(
        "net-scoped-actual-cfg {:?}: {:?}",
        function.id(),
        function.blocks
    );

    let [read] = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == entry.id
                && row.operation
                    == Operation::Read {
                        source: PlaceAccess::Loan(*scope),
                    }
                && sources.slice(row.origin.span()) == Ok("scope")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual scope read");
    };
    let [EntityId::Value(scope_value)] = read.results.as_slice() else {
        panic!("scalar scope read");
    };
    let [zero] = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == entry.id
                && row.operation == Operation::Constant(ScalarConstant::Integer(0))
                && sources.slice(row.origin.span()) == Ok("0u")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual zero");
    };
    let [EntityId::Value(zero_value)] = zero.results.as_slice() else {
        panic!("scalar zero operand");
    };
    let [comparison] = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == entry.id
                && row.operation
                    == Operation::Compare {
                        operator: ComparisonOperator::Equal,
                        left: *scope_value,
                        right: *zero_value,
                    }
                && sources.slice(row.origin.span()) == Ok("scope == 0u")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact first guard comparison");
    };
    let [EntityId::Value(predicate)] = comparison.results.as_slice() else {
        panic!("Boolean guard result");
    };
    let term = entry.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("actual guard split");
    };
    assert_eq!(condition, predicate);
    assert_eq!(
        sources.slice(term.origin.span()),
        Ok("if (scope == 0u) {\n        return \"scope is 0\"\n    }")
    );
    assert_ne!(when_true.target, when_false.target);
    let check_return = |edge: &crate::ssa::model::Edge, bytes: &[u8]| {
        assert!(edge.arguments.is_empty());
        let block = function.block(edge.target).unwrap();
        assert!(block.parameters.is_empty());
        let [literal] = function.instructions.iter().filter(|row| {
            row.block == block.id
                && matches!(&row.operation, Operation::StringLiteral { bytes: actual, .. } if actual == bytes)
        }).collect::<Vec<_>>()[..] else { panic!("actual selected literal return"); };
        let [EntityId::Value(value)] = literal.results.as_slice() else {
            panic!("actual owned String");
        };
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.as_slice() == [*value])
        );
    };
    check_return(when_true, b"scope is 0");

    let continuation = function.block(when_false.target).unwrap();
    let [EntityId::Loan(transported)] = continuation.parameters.as_slice() else {
        panic!("one transported s0 loan in the actual fallthrough");
    };
    assert_ne!(transported, s0);
    assert_ne!(transported, scope);
    assert_eq!(when_false.arguments.as_slice(), [EntityId::Loan(*s0)]);
    let transported_entity = function.entity(EntityId::Loan(*transported)).unwrap();
    assert_eq!(
        transported_entity.ty,
        function.entity(EntityId::Loan(*s0)).unwrap().ty
    );
    assert_eq!(
        transported_entity.definition,
        Definition::BlockParameter {
            block: continuation.id,
            index: 0
        }
    );
    // There may not be another predecessor that supplies a different root.
    let mut ingress = Vec::new();
    for block in &function.blocks {
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                for edge in [when_true, when_false] {
                    if edge.target == continuation.id {
                        ingress.push((block.id, edge));
                    }
                }
            }
            TerminatorKind::Branch(edge) => {
                if edge.target == continuation.id {
                    ingress.push((block.id, edge));
                }
            }
            TerminatorKind::Return { .. } => {}
            _ => panic!("unexpected edge kind in exact scalar guard"),
        }
    }
    assert_eq!(ingress.as_slice(), [(entry.id, when_false)]);

    let [begin] = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == continuation.id
                && row.operation
                    == Operation::SharedReborrow {
                        source: *transported,
                    }
                && sources.slice(row.origin.span()) == Ok("s0")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual reborrow of transported s0");
    };
    let [EntityId::Loan(child)] = begin.results.as_slice() else {
        panic!("child Shared loan");
    };
    let child_entity = function.entity(EntityId::Loan(*child)).unwrap();
    assert_eq!(child_entity.ty, transported_entity.ty);
    assert_eq!(
        child_entity.definition,
        Definition::InstructionResult {
            instruction: begin.id,
            index: 0
        }
    );
    let [call] = function
        .instructions
        .iter()
        .filter(|row| {
            row.block == continuation.id
                && sources.slice(row.origin.span()) == Ok("netLinkLocal(s0)")
                && matches!(&row.operation, Operation::DirectCall { receiver: None, arguments, .. }
                if arguments.as_slice() == [EntityId::Loan(*child)])
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual direct call with only the reborrow");
    };
    let Operation::DirectCall { callee, .. } = call.operation else {
        unreachable!()
    };
    let helper = module.function(callee).unwrap();
    assert_eq!(
        helper.origin.span().source_id(),
        function.origin.span().source_id()
    );
    assert!(
        sources
            .slice(helper.origin.span())
            .is_ok_and(|text| text.starts_with("private fun netLinkLocal(s0: UShort): Boolean ="))
    );
    let [EntityId::Value(call_result)] = call.results.as_slice() else {
        panic!("actual Boolean call result");
    };
    let [end] = function
        .instructions
        .iter()
        .filter(|row| row.operation == Operation::BorrowEnd { loan: *child })
        .collect::<Vec<_>>()[..]
    else {
        panic!("child ended once");
    };
    assert_eq!(end.block, continuation.id);
    let position = |id| {
        continuation
            .instructions
            .iter()
            .position(|actual| *actual == id)
            .unwrap()
    };
    assert!(position(begin.id) < position(call.id) && position(call.id) < position(end.id));
    assert!(!function.instructions.iter().any(|row| matches!(row.operation, Operation::BorrowEnd { loan } if loan == *transported || loan == *s0 || loan == *scope)));
    let next = continuation.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &next.kind
    else {
        panic!("actual second guard split");
    };
    assert_eq!(condition, call_result);
    // The source guard negates the predicate; the false call result returns
    // the explanatory String, while a true result reaches the empty return.
    assert_eq!(
        sources.slice(next.origin.span()),
        Ok("if (!netLinkLocal(s0)) {\n        return \"scope on a non-link-local address\"\n    }")
    );
    assert_ne!(when_true.target, when_false.target);
    check_return(when_false, b"scope on a non-link-local address");
    check_return(when_true, b"");
}
