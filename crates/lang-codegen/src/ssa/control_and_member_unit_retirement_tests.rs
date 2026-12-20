//! Exact original control/member sources; compare ordinary Unit before retiring Single.
#[path = "control_and_member_unit_retirement_tests/owned_elvis_rhs.rs"]
mod owned_elvis_rhs;

use super::analyze_single_root;
use crate::{
    llvm::render_verified_program,
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::{
        LoweringErrorKind,
        model::{
            ComparisonOperator, Edge, EntityId, Function, Operation, PlaceAccess, ScalarConstant,
            TerminatorKind, ValueId,
        },
        verify::verify_program,
    },
};
use lang_frontend::{name_resolution::SymbolKind, type_checking::UnitCallTarget};

#[test]
fn original_numeric_when_matches_one_and_returns_the_corresponding_arm() {
    let text = "fun numeric(input: Int): Int = when (input) {\n\
             1 -> 2\n\
             else -> 3\n\
         }";
    let (unit, entry) = analyze_single_root(text, "numeric");
    let (program, entry) = unit
        .lower_entry(entry)
        .expect("ordinary numeric when lowers");
    verify_program(&program).unwrap();
    render_verified_program(&program).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let [EntityId::Loan(input)] = function.blocks[0].parameters.as_slice() else {
        panic!("the original Int parameter is borrowed");
    };
    let [branch] = function
        .blocks
        .iter()
        .filter_map(|block| {
            let term = block.terminator.as_ref().unwrap();
            matches!(term.kind, TerminatorKind::Conditional { .. }).then_some(term)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one numeric match");
    };
    let TerminatorKind::Conditional {
        condition,
        ref when_true,
        ref when_false,
    } = branch.kind
    else {
        unreachable!();
    };
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    } = definition(function, condition)
    else {
        panic!("match dispatch uses actual equality");
    };
    assert!(
        (reads(function, *left, *input) && literal(function, *right, 1))
            || (reads(function, *right, *input) && literal(function, *left, 1))
    );
    assert!(literal(
        function,
        returned_on_edge(function, when_true, None),
        2
    ));
    assert!(literal(
        function,
        returned_on_edge(function, when_false, None),
        3
    ));
}

fn definition(function: &Function, value: ValueId) -> &Operation {
    &function
        .instructions
        .iter()
        .find(|instruction| instruction.results.contains(&EntityId::Value(value)))
        .expect("value has an instruction definition")
        .operation
}

fn reads(function: &Function, value: ValueId, parameter: crate::ssa::model::LoanId) -> bool {
    matches!(definition(function, value), Operation::Read { source: PlaceAccess::Loan(loan) } if *loan == parameter)
}

fn literal(function: &Function, value: ValueId, expected: i128) -> bool {
    matches!(definition(function, value), Operation::Constant(ScalarConstant::Integer(integer)) if *integer == expected)
}

fn returned_on_edge<'a>(
    function: &'a Function,
    mut edge: &'a Edge,
    mut implicit_view: Option<crate::ssa::model::LoanId>,
) -> ValueId {
    let mut forwarded = std::collections::BTreeMap::<ValueId, ValueId>::new();
    let resolve = |forwarded: &std::collections::BTreeMap<ValueId, ValueId>, value| {
        forwarded.get(&value).copied().unwrap_or(value)
    };
    for _ in 0..function.blocks.len() {
        let block = function.block(edge.target).unwrap();
        let parameters = if let Some(view) = implicit_view.take() {
            let (parameter, explicit) = block.parameters.split_last().unwrap();
            assert_eq!(*parameter, EntityId::Loan(view));
            explicit
        } else {
            &block.parameters
        };
        assert_eq!(parameters.len(), edge.arguments.len());
        let next: Vec<_> = parameters
            .iter()
            .zip(&edge.arguments)
            .filter_map(|(parameter, argument)| match (parameter, argument) {
                (EntityId::Value(parameter), EntityId::Value(argument)) => {
                    Some((*parameter, resolve(&forwarded, *argument)))
                }
                _ => None,
            })
            .collect();
        forwarded.extend(next);
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => edge = next,
            TerminatorKind::Return { values } => {
                let [value] = values.as_slice() else {
                    panic!("one Int result");
                };
                return resolve(&forwarded, *value);
            }
            other => panic!("expected straight path from selected arm: {other:?}"),
        }
    }
    panic!("numeric match arm unexpectedly cycles");
}

#[test]
fn original_copyable_elvis_returns_the_payload_or_the_fallback_through_refine() {
    assert_copyable_elvis_return("fun choose(input: Int?): Int = input ?: 0");
    assert_copyable_elvis_return("fun choose(input: Int?): Int { return (input ?: 0) }");
}

fn assert_copyable_elvis_return(text: &str) {
    let (unit, declaration) = analyze_single_root(text, "choose");
    let (lowered, routed) = crate::ssa::refine::observe_routing(|| unit.lower_entry(declaration));
    let (program, entry) = lowered.expect("ordinary Copyable Elvis lowers");
    verify_program(&program).unwrap();
    render_verified_program(&program).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert!(routed.contains(&function.name), "{routed:?}");

    let [branch] = function
        .blocks
        .iter()
        .filter_map(|block| block.terminator.as_ref())
        .filter(|term| matches!(term.kind, TerminatorKind::NullableBranch { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one nullable dispatch");
    };
    let origin = branch.origin.span();
    assert_eq!(origin.source_id(), unit.parsed().source_id());
    assert_eq!(unit.sources().slice(origin), Ok("input ?: 0"));
    let TerminatorKind::NullableBranch {
        when_null,
        when_non_null,
        view,
        ..
    } = &branch.kind
    else {
        unreachable!();
    };
    assert!(literal(
        function,
        returned_on_edge(function, when_null, None),
        0
    ));
    assert!(matches!(
        definition(function, returned_on_edge(function, when_non_null, Some(*view))),
        Operation::NullableTake { proof, .. } if proof == view
    ));
}

#[test]
fn original_owned_elvis_moves_the_same_wrapper_along_its_actual_edges() {
    // Keep the source of elvis_temporary_source_is_transferred_or_cleaned_on_return.
    // Frontend acceptance and cleanup endpoints do not prove SSA ownership transport.
    let text = "class Node {}\nfun make(): Node? = Node()\nfun read(x: Node) {}\nfun run() {
            val selected = make() ?: return
            val used = read(selected)
        }";
    assert_owned_elvis(text, "make()");
}

#[test]
fn grouped_owned_elvis_reuses_the_original_call_cleanup() {
    let text = "class Node {}\nfun make(): Node? = Node()\nfun read(x: Node) {}\nfun run() {
            val selected = ((make())) ?: return
            val used = read(selected)
        }";
    assert_owned_elvis(text, "((make()))");
}

fn assert_owned_elvis(text: &str, operand: &str) {
    let unit = UnitSource::analyze("owned-elvis.ko", text).expect("strict Unit admission");
    unit.assert_frontend_clean();
    let entry = unit.declaration("run", SymbolKind::Function);
    let (program, entry) = unit
        .lower_entry(entry)
        .expect("owned Elvis must lower through Unit");
    verify_program(&program).unwrap();
    render_verified_program(&program).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let branches = function
        .blocks
        .iter()
        .filter_map(|block| {
            let term = block.terminator.as_ref()?;
            match &term.kind {
                TerminatorKind::NullableBranch {
                    owner,
                    when_null,
                    when_non_null,
                    view,
                } => Some((term.origin.span(), *owner, when_null, when_non_null, *view)),
                _ => None,
            }
        })
        .collect::<Vec<_>>();
    let [(span, owner, when_null, when_non_null, proof)] = branches.as_slice() else {
        panic!("one source-qualified nullable branch");
    };
    let expected = format!("{operand} ?: return");
    assert_eq!(unit.sources().slice(*span), Ok(expected.as_str()));
    let calls = function
        .instructions
        .iter()
        .filter(|item| {
            matches!(item.operation, Operation::DirectCall { .. })
                && unit.sources().slice(item.origin.span()) == Ok("make()")
        })
        .collect::<Vec<_>>();
    let [call] = calls.as_slice() else {
        panic!("evaluate make() once");
    };
    assert_eq!(call.results, [EntityId::Value(*owner)]);
    let incoming = |edge: &Edge| {
        let column = edge
            .arguments
            .iter()
            .position(|argument| *argument == EntityId::Value(*owner))
            .unwrap();
        let EntityId::Value(owner) = function.block(edge.target).unwrap().parameters[column] else {
            panic!("the original wrapper is carried along the edge");
        };
        owner
    };
    let null_owner = incoming(when_null);
    let present_owner = incoming(when_non_null);
    let null_block = function.block(when_null.target).unwrap();
    assert_eq!(
        null_block.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { values: vec![] }
    );
    assert!(
        null_block
            .instructions
            .iter()
            .any(|id| function.instruction(*id).unwrap().operation
                == Operation::Drop { owner: null_owner })
    );
    let takes = function
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::NullableTake { .. }))
        .collect::<Vec<_>>();
    let [take] = takes.as_slice() else {
        panic!("one real consuming extraction");
    };
    assert_eq!(take.block, when_non_null.target);
    assert_eq!(
        take.operation,
        Operation::NullableTake {
            owner: present_owner,
            proof: *proof
        }
    );
    let [EntityId::Value(payload)] = take.results.as_slice() else {
        panic!("one original payload");
    };
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|inst| inst.operation == Operation::Drop { owner: *payload })
            .count(),
        1
    );
    for (producer, expected) in [("Node()", b"read\n" as &[u8]), ("null", b"")] {
        let native = text
            .replace("Node? = Node()", &format!("Node? = {producer}"))
            .replace(
                "fun read(x: Node) {}",
                "fun read(x: Node) { println(\"read\") }",
            );
        let output = crate::native_tests::emit_link_and_run("owned-elvis.ko", &native, "run");
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected);
    }
}

// Single rejected both calls. Unit lowers the two exact source members;
// the spelling `inv` must not change target selection or produce an intrinsic.
#[test]
fn original_ordinary_and_inv_are_source_members_not_integer_intrinsics() {
    for method in ["ordinary", "inv"] {
        let text = format!(
            "class Sample {{ fun {method}(): Int = 7 }}\nfun entry(): Int = Sample().{method}()"
        );
        let unit = UnitSource::analyze("lowering.ko", &text).expect("strict Unit admission");
        unit.assert_frontend_clean();
        assert!(unit.types().integer_operations().is_empty());
        let [call] = unit.types().calls() else {
            panic!("one actual member-call descriptor for {method}");
        };
        let UnitCallTarget::Symbol(callee) = call.target() else {
            panic!("source-local selected member, never an intrinsic");
        };
        assert!(call.receiver().is_some());
        let names = &unit.names().names().source_units()[callee.source_unit().index()];
        let declaration = names
            .resolution()
            .symbols()
            .get(callee.symbol().index())
            .unwrap();
        assert_eq!(declaration.name(), method);
        let entry = unit.declaration("entry", SymbolKind::Function);
        let (program, entry) = unit
            .lower_entry(entry)
            .expect("the exact source member call lowers through Unit");
        verify_program(&program).unwrap();
        render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert!(!function.instructions.iter().any(|instruction| {
            matches!(
                instruction.operation,
                Operation::IntegerNot { .. } | Operation::IntegerBitwise { .. }
            )
        }));
        let calls = function
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::DirectCall {
                    callee,
                    receiver: Some(_),
                    ..
                } => Some(callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [target] = calls.as_slice() else {
            panic!("one actual method call");
        };
        let member = module.function(*target).unwrap();
        assert!(
            unit.sources()
                .slice(member.origin.span())
                .unwrap()
                .contains(&format!("fun {method}()"))
        );
    }
}

const LOOP_POINTER_CAPTURE: &str = r#"
fun run(flags: List<Int>) {
    var g: move () -> Unit = move { println("prior") }
    for (_ in flags) {
        val f = move { g() }
        g = move { println("next") }
        val used = f()
    }
}
fun main(): Unit { run(listOf(1, 2)) }
"#;

#[test]
fn owned_pointer_capture_uses_the_incoming_loop_value_before_reset() {
    let unit = UnitSource::analyze("loop-owner.ko", LOOP_POINTER_CAPTURE).unwrap();
    unit.assert_frontend_clean();
    let entry = unit.declaration("main", SymbolKind::Function);
    let (program, _) = unit
        .lower_entry(entry)
        .expect("checked loop pointer layout");
    verify_program(&program).unwrap();
    render_verified_program(&program).unwrap();
    let output =
        crate::native_tests::emit_link_and_run("loop-owner.ko", LOOP_POINTER_CAPTURE, "main");
    // f is invoked after g changes: the old pointer must have moved into f.
    // On the second round it must not be substituted with g's initializer.
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"prior\nnext\n");
}

#[test]
fn incoming_loop_pointer_layout_rejects_a_same_type_environment_reset() {
    let source = LOOP_POINTER_CAPTURE
        .replace("    var g:", "    val marker = true\n    var g:")
        .replace(
            r#"g = move { println("next") }"#,
            r#"g = move { if (marker) { println("next") } else { println("other") } }"#,
        );
    let unit = UnitSource::analyze("loop-owner.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let entry = unit.declaration("run", SymbolKind::Function);
    let Err(error) = unit.lower_entry(entry) else {
        panic!("an environment-carrying backedge cannot use pointer storage");
    };
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    assert_eq!(unit.sources().slice(error.span.unwrap()), Ok("g"));
}

#[test]
fn original_pending_owned_argument_keeps_both_sources_until_later_return() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget},
        type_checking::UnitExpressionId,
    };

    let text = "fun consume(own xs: List<Int>, done: Unit) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {
            consume(if (flag) xs else ys, return)
        }";
    let unit = UnitSource::analyze("pending-owned.ko", text).unwrap();
    unit.assert_frontend_clean();
    let declaration = unit.declaration("run", SymbolKind::Function);
    let source = unit.names().names().index().declarations()[declaration.index()].source_unit();
    let expression = |spelling| {
        let (expression, _) = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| unit.sources().slice(node.span()) == Ok(spelling))
            .unwrap();
        UnitExpressionId::new(source, expression)
    };
    let actual = expression("if (flag) xs else ys");
    let later_return = expression("return");
    let call = expression("consume(if (flag) xs else ys, return)");
    let owned = unit.ownership();
    assert!(owned.call_site_was_entered(call));
    assert!(owned.call_argument_completed(actual));
    assert_eq!(owned.call_may_dispatch(call), Some(false));
    let pending = owned
        .drops()
        .iter()
        .filter(|drop| drop.target() == UnitDropTarget::Temporary(actual))
        .collect::<Vec<_>>();
    assert!(
        !pending.is_empty(),
        "selected owner reaches actual return: {:?}",
        owned.drops()
    );
    assert!(
        pending
            .iter()
            .all(|drop| drop.point() == UnitDropPoint::ControlTransfer(later_return))
    );

    let (program, entry) = unit.lower_entry(declaration).unwrap();
    verify_program(&program).unwrap();
    render_verified_program(&program).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert!(
        function
            .instructions
            .iter()
            .all(|inst| !matches!(inst.operation, Operation::DirectCall { .. })),
        "later argument returns before consume can take custody"
    );
    let [EntityId::Value(xs), EntityId::Value(ys), EntityId::Loan(_)] =
        function.blocks[0].parameters.as_slice()
    else {
        panic!("two owned inputs and one borrowed flag");
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &function.blocks[0].terminator.as_ref().unwrap().kind
    else {
        panic!("the original flag selects the pending owner");
    };
    let true_drops = owner_drops_on_straight_path(function, when_true);
    let false_drops = owner_drops_on_straight_path(function, when_false);
    for (drops, selected, other) in [(&true_drops, *xs, *ys), (&false_drops, *ys, *xs)] {
        let roots = drops.iter().map(|(_, root)| *root).collect::<Vec<_>>();
        assert_eq!(roots.len(), 2);
        assert!(roots.contains(&selected) && roots.contains(&other));
    }
    assert!(
        true_drops
            .iter()
            .any(|(slot, root)| *root == *xs && false_drops.contains(&(*slot, *ys))),
        "one pending cleanup slot must follow the selected owner on both arms: {true_drops:?}, {false_drops:?}",
    );
    let executable = format!(
        "{text}\nfun main(): Unit {{ run(listOf(1), listOf(2), true); run(listOf(3), listOf(4), false) }}"
    );
    let output = crate::native_tests::emit_link_and_run("pending-owned.ko", &executable, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"");
}

fn owner_drops_on_straight_path<'a>(
    function: &'a Function,
    mut edge: &'a Edge,
) -> Vec<(ValueId, ValueId)> {
    let mut roots = std::collections::BTreeMap::new();
    let mut drops = Vec::new();
    for _ in 0..function.blocks.len() {
        let block = function.block(edge.target).unwrap();
        let incoming = block
            .parameters
            .iter()
            .zip(&edge.arguments)
            .filter_map(|(p, arg)| match (p, arg) {
                (EntityId::Value(parameter), EntityId::Value(value)) => {
                    Some((*parameter, roots.get(value).copied().unwrap_or(*value)))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        roots.extend(incoming);
        for instruction in &block.instructions {
            if let Operation::Drop { owner } = function.instruction(*instruction).unwrap().operation
            {
                drops.push((owner, roots.get(&owner).copied().unwrap_or(owner)));
            }
        }
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => edge = next,
            TerminatorKind::Return { .. } => return drops,
            other => panic!("unexpected pending-owner path: {other:?}"),
        }
    }
    panic!("pending-owner path cycles");
}

#[test]
fn loop_exit_does_not_conflate_pointer_and_capturing_callable_layouts() {
    const SOURCE: &str = r#"
fun run(flags: List<Int>) {
    var g: move () -> Unit = move { println("prior") }
    var f: move () -> Unit = move { println("empty") }
    for (_ in flags) {
        block { f = move { g() } }
        g = move { println("next") }
    }
    val used = f()
}
fun main(): Unit {
    run(listOf<Int>())
    run(listOf(1))
    run(listOf(1, 2))
}
"#;
    let unit = UnitSource::analyze("outside-loop-owner.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let entry = unit.declaration("main", SymbolKind::Function);
    let Err(error) = unit.lower_entry(entry) else {
        panic!("the loop must not join the initial pointer and captured thunk as one layout");
    };
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    assert_eq!(
        unit.sources().slice(error.span.unwrap()),
        Ok("move { g() }")
    );
    // A zero-iteration exit has the original pointer; a real iteration
    // installs an environment. The local callback test above does not need
    // such a join because it calls f before leaving the current loop body.
}
