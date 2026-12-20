//! A real synchronous initializer is the only witness for the borrowed range field.
use super::*;
use crate::ssa::verify::{VerifyErrorKind, VerifyLocation};

const MAP: &str = r#"package app
import koven.algorithms.*
fun main() {
    val xs = listOf(1, 2, 3)
    val ys = xs.drop(1).map { it * 2 }
    println("${ys[1]}")
}
"#;

#[test]
fn view_initializer_borrows_the_descriptor_only_until_list_generation() {
    let program = unit(MAP);
    let module = &program.modules[0];
    let (caller, thunk, captures) = module
        .functions
        .iter()
        .find_map(|f| {
            f.instructions.iter().find_map(|i| match &i.operation {
                Operation::ClosureConstruct {
                    thunk, captures, ..
                } => Some((f, *thunk, captures)),
                _ => None,
            })
        })
        .unwrap();
    assert!(captures.iter().any(|capture| {
        let ClosureCaptureOperand::Shared(loan) = capture else {
            return false;
        };
        let ty = caller
            .entity(EntityId::Loan(*loan))
            .unwrap()
            .ty
            .semantic_type();
        matches!(module.type_kind(ty), Some(SsaTypeKind::RangeView { .. }))
    }));
    let thunk = module.function(thunk).unwrap();
    assert!(
        thunk
            .instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::RangeElementPlace { .. }))
    );
    assert!(
        thunk
            .instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::CallableInvokeView { .. }))
    );
    assert!(
        caller
            .instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::ContainerGenerateBorrowed { .. }))
    );
}

#[test]
fn view_initializer_verifier_rejects_forwarding_escape_and_reused_storage() {
    // Do not pass any mutated program to LLVM or native emission.
    for variant in [
        "forward",
        "relay view",
        "return",
        "environment",
        "reference",
        "owned",
    ] {
        let mut program = unit(MAP);
        let module = &mut program.modules[0];
        let caller = module
            .functions
            .iter_mut()
            .find(|f| {
                f.instructions
                    .iter()
                    .any(|i| matches!(i.operation, Operation::ContainerGenerateBorrowed { .. }))
            })
            .unwrap();
        let (closure, owner) = caller
            .instructions
            .iter()
            .find_map(|i| match (&i.operation, i.results.as_slice()) {
                (Operation::ClosureConstruct { closure, .. }, [EntityId::Value(owner)]) => {
                    Some((*closure, *owner))
                }
                _ => None,
            })
            .unwrap();
        match variant {
            "relay view" => {
                let project = module
                    .functions
                    .iter_mut()
                    .flat_map(|f| &mut f.instructions)
                    .find(|i| matches!(i.operation, Operation::RangeElementPlace { .. }))
                    .unwrap();
                let Operation::RangeElementPlace { view, .. } = project.operation else {
                    unreachable!()
                };
                project.operation = Operation::SharedReborrow { source: view };
            }
            "forward" => {
                let generate = caller
                    .instructions
                    .iter_mut()
                    .find(|i| matches!(i.operation, Operation::ContainerGenerateBorrowed { .. }))
                    .unwrap();
                let Operation::ContainerGenerateBorrowed { initializer, .. } = generate.operation
                else {
                    unreachable!()
                };
                generate.operation = Operation::SharedReborrow {
                    source: initializer,
                };
            }
            "return" => {
                let exit = caller
                    .blocks
                    .iter_mut()
                    .filter_map(|b| b.terminator.as_mut())
                    .find(|t| matches!(t.kind, TerminatorKind::Return { .. }))
                    .unwrap();
                exit.kind = TerminatorKind::Return {
                    values: vec![owner],
                };
            }
            _ => {
                let Some(SsaTypeKind::ConcreteClosure {
                    environment,
                    captures,
                    ..
                }) = module.type_kind(closure)
                else {
                    unreachable!()
                };
                let index = captures
                    .iter()
                    .position(|capture| {
                        matches!(
                            module.type_kind(capture.ty),
                            Some(SsaTypeKind::RangeView { .. })
                        )
                    })
                    .unwrap();
                let reference = module.aggregate_fields(*environment).unwrap()[index];
                if variant == "owned" {
                    let SsaTypeKind::ConcreteClosure { captures, .. } =
                        &mut module.types[closure.index()]
                    else {
                        unreachable!()
                    };
                    captures[index].mode = ClosureCaptureMode::Owned;
                } else {
                    let field = if variant == "environment" {
                        *environment
                    } else {
                        reference
                    };
                    module.intern_type(SsaTypeKind::Aggregate {
                        name: "unexpected.storage".into(),
                        fields: vec![field],
                        ownership: Ownership::MoveOnly,
                    });
                }
            }
        }
        let errors = verify_program(&program).expect_err(variant);
        assert!(errors.errors.iter().any(|error| matches!(error.kind,
            VerifyErrorKind::InvalidTypeDefinition { reason: "range metadata cannot be stored in an owning field, container or capture" }
        )), "{variant}: {errors:?}");
    }
}

const MUTATING: &str = r#"package app
import koven.algorithms.*
fun main() {
    val xs = listOf(1, 2, 3)
    var calls = 0
    var trace = 0
    val step = 1
    val ys = xs.drop(1).map { x ->
        calls = calls + 1
        trace = trace * 10 + x
        x + step
    }
    println("${ys[1]} ${calls} ${trace}")
}
"#;

fn generation(module: &mut Module) -> (&mut Function, usize) {
    module.functions.iter_mut().find_map(|f| {
        let index = f.instructions.iter().position(|i| {
            matches!(&i.operation, Operation::ContainerGenerate { arguments, .. } if !arguments.is_empty())
        })?;
        Some((f, index))
    }).expect("a private worker with a synchronous initializer")
}

fn generation_source(module: &mut Module) -> (InstructionId, SsaTypeId, SsaTypeId) {
    let (worker, index) = generation(module);
    let op = &worker.instructions[index];
    let Operation::ContainerGenerate {
        container,
        ref arguments,
        ..
    } = op.operation
    else {
        unreachable!()
    };
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = worker.entity(arguments[0]).unwrap().ty
    else {
        panic!("the source must stay shared")
    };
    let id = op.id;
    let (result, element) = module.sequential_container(container).unwrap();
    assert_eq!(result, SequentialContainerKind::List);
    (id, target, element)
}

fn assert_rejected_at_generation(program: &Program, id: InstructionId) {
    let errors = verify_program(program).expect_err("invalid initializer loan provenance");
    assert!(
        errors
            .errors
            .iter()
            .any(|e| e.location == VerifyLocation::Instruction(id)
                && matches!(e.kind, VerifyErrorKind::OperationContract { .. })),
        "{errors:?}"
    );
}

/// A differently named trusted extension must borrow the actual container
/// while retaining List as the result and keeping the capture loans ordered.
#[test]
fn mutating_sequence_map_borrows_the_concrete_source() {
    use SequentialContainerKind::{Array, MutableList};
    for (kind, factory) in [(Array, "arrayOf"), (MutableList, "mutableListOf")] {
        let consumer = MUTATING
            .replace("listOf", factory)
            .replace("xs.drop(1).map", "xs.project");
        let provider = format!(
            "borrow fun <T, R> {kind:?}<T>.project(f: (T) -> R): List<R> = List<R>(this.size) {{ i -> f(this[i]) }}"
        );
        let (mut program, _) = unit_with_provider_entry(&consumer, &provider);
        let module = &mut program.modules[0];
        let (id, target, element) = generation_source(module);
        assert_eq!(module.sequential_container(target), Some((kind, element)));
        let (worker, index) = generation(module);
        let Operation::ContainerGenerate { arguments, .. } =
            &mut worker.instructions[index].operation
        else {
            unreachable!()
        };
        arguments.swap(1, 2);
        assert_rejected_at_generation(&program, id);
    }
}

/// Allowing these sources directly must not authorize a View of either one.
#[test]
fn mutating_sequence_map_rejects_a_forged_non_list_view_at_generation() {
    for kind in [
        SequentialContainerKind::Array,
        SequentialContainerKind::MutableList,
    ] {
        let mut program = unit(MUTATING);
        let module = &mut program.modules[0];
        let (id, view, element) = generation_source(module);
        let source = module.add_sequential_container_type(kind, element).unwrap();
        module.types[view.index()] = SsaTypeKind::RangeView { source };
        assert_rejected_at_generation(&program, id);
    }
}

#[test]
fn mutating_view_initializer_preserves_the_view_index_and_exact_capture_modes() {
    let mut program = unit(MUTATING);
    let module = &mut program.modules[0];
    let (worker, index) = generation(module);
    let Operation::ContainerGenerate {
        initializer,
        ref arguments,
        ..
    } = worker.instructions[index].operation
    else {
        unreachable!()
    };
    let inputs = arguments
        .iter()
        .map(|&e| worker.entity(e).unwrap().ty)
        .collect::<Vec<_>>();
    let initializer = module.function(initializer).unwrap();
    let entry = &initializer.blocks[0].parameters;
    let types = entry
        .iter()
        .map(|&e| initializer.entity(e).unwrap().ty)
        .collect::<Vec<_>>();
    assert_eq!(&types[..inputs.len()], inputs);
    let [
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: view,
        },
        a,
        b,
        step,
        index,
    ] = types.as_slice()
    else {
        panic!("expected the source, three captures and an index")
    };
    assert!(matches!(
        module.type_kind(*view),
        Some(SsaTypeKind::RangeView { .. })
    ));
    assert!(matches!(
        a,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        }
    ));
    assert_eq!(a, b);
    assert!(matches!(
        step,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    assert_eq!(step, index);
    assert!(
        initializer
            .instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::RangeElementPlace { .. }))
    );
    assert!(
        initializer
            .instructions
            .iter()
            .any(|i| matches!(&i.operation,
        Operation::DirectCall { arguments, receiver: None, .. } if arguments[..3] == entry[1..4]))
    );
    assert!(!initializer.instructions.iter().any(|i| matches!(
        i.operation,
        Operation::ClosureConstruct { .. } | Operation::CallableInvokeView { .. }
    )));
}

#[test]
fn mutating_view_initializer_rejects_missing_reordered_and_aliased_loans() {
    for change in ["missing", "view", "permission", "same-type", "duplicate"] {
        let mut program = unit(MUTATING);
        let (worker, index) = generation(&mut program.modules[0]);
        let Operation::ContainerGenerate { arguments, .. } =
            &mut worker.instructions[index].operation
        else {
            unreachable!()
        };
        match change {
            "missing" => {
                arguments.pop();
            }
            "view" => arguments.swap(0, 3),
            "permission" => arguments.swap(1, 3),
            "same-type" => arguments.swap(1, 2),
            "duplicate" => arguments[2] = arguments[1],
            _ => unreachable!(),
        }
        let errors = verify_program(&program).expect_err(change);
        assert!(
            errors
                .errors
                .iter()
                .any(|e| matches!(e.kind, VerifyErrorKind::OperationContract { .. })),
            "{change}: {errors:?}"
        );
    }
}

#[test]
fn mutating_view_initializer_rejects_a_loan_ended_before_the_loop() {
    let mut program = unit(MUTATING);
    let (worker, index) = generation(&mut program.modules[0]);
    let generate = &worker.instructions[index];
    let Operation::ContainerGenerate { arguments, .. } = &generate.operation else {
        unreachable!()
    };
    let EntityId::Loan(loan) = arguments[1] else {
        unreachable!()
    };
    let (block, id, origin) = (generate.block, generate.id, generate.origin.clone());
    let exit = worker.blocks[block.index()].terminator.take();
    let (end, _) = worker
        .append_instruction(block, Operation::BorrowEnd { loan }, vec![], origin)
        .unwrap();
    let body = &mut worker.blocks[block.index()];
    body.terminator = exit;
    let at = body.instructions.iter().position(|&i| i == id).unwrap();
    assert_eq!(body.instructions.pop(), Some(end));
    body.instructions.insert(at, end);
    let errors =
        verify_program(&program).expect_err("the particular capture loan must remain active");
    assert!(
        errors.errors.iter().any(
            |e| matches!(e.kind, VerifyErrorKind::LoanInactive { loan: ended } if ended == loan)
        ),
        "{errors:?}"
    );
}

#[test]
fn mutating_view_initializer_rejects_substitution_at_the_thunk_call() {
    for change in ["same-type", "index", "read", "return"] {
        let mut program = unit(MUTATING);
        let module = &mut program.modules[0];
        let (worker, index) = generation(module);
        let Operation::ContainerGenerate { initializer, .. } = worker.instructions[index].operation
        else {
            unreachable!()
        };
        let init = module.function_mut(initializer).unwrap();
        let index = *init.blocks[0].parameters.last().unwrap();
        let args = init
            .instructions
            .iter_mut()
            .find_map(|i| match &mut i.operation {
                Operation::DirectCall { arguments, .. } => Some(arguments),
                _ => None,
            })
            .unwrap();
        match change {
            "same-type" => args.swap(0, 1),
            "index" => args[2] = index,
            "read" | "return" => {
                let EntityId::Loan(step) = args[2] else {
                    unreachable!()
                };
                let read = init
                    .instructions
                    .iter_mut()
                    .find(|row| {
                        matches!(row.operation, Operation::Read { source: PlaceAccess::Loan(loan) }
                        if EntityId::Loan(loan) == index)
                    })
                    .unwrap();
                if change == "read" {
                    read.operation = Operation::Read {
                        source: PlaceAccess::Loan(step),
                    };
                } else {
                    let [EntityId::Value(value)] = read.results.as_slice() else {
                        unreachable!()
                    };
                    init.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Return {
                        values: vec![*value],
                    };
                }
            }
            _ => unreachable!(),
        }
        let errors = verify_program(&program).expect_err(change);
        assert!(
            errors
                .errors
                .iter()
                .any(|e| matches!(e.kind, VerifyErrorKind::OperationContract { .. })),
            "{change}: {errors:?}"
        );
    }
}

/// Scalar inputs, outputs, and exclusive captures may differ in type while the
/// generated container remains List<R> and the loop index remains Koven Int.
#[test]
fn mutating_sequence_map_supports_mixed_scalar_elements_and_captures() {
    let source = r#"package app
import koven.algorithms.*
fun main() {
    val xs = listOf(10L, 20L, 30L)
    var sum = 0L
    val ys = xs.drop(1).map { x ->
        sum += x
        x >= 25L
    }
    println("${ys[0]},${ys[1]},$sum")
}
"#;
    let mut program = unit(source);
    let module = &mut program.modules[0];
    let (_id, target, element) = generation_source(module);
    assert_eq!(module.type_kind(element), Some(&SsaTypeKind::Boolean));
    assert!(matches!(
        module.type_kind(target),
        Some(SsaTypeKind::RangeView { .. })
    ));
    verify_program(&program).expect("mixed scalar synchronous map verifies");
}

/// Synchronous map with exclusive scalar captures may borrow non-scalar elements
/// (such as MoveOnly classes and Strings) as long as the generated List<R> and
/// captured locals remain scalar primitives.
#[test]
fn mutating_sequence_map_borrows_move_only_and_string_elements_into_scalar_lists() {
    let source = r#"package app
import koven.algorithms.*
class Item(val n: Int) { deinit() { println("drop ${this.n}") } }
fun main() {
    val xs = listOf(Item(1), Item(2), Item(3))
    var sum = 0
    val ys = xs.drop(1).map { item ->
        sum += item.n
        item.n * 10
    }
    println("${ys[0]},${ys[1]},$sum")
}
"#;
    let mut program = unit(source);
    let module = &mut program.modules[0];
    let (_id, target, element) = generation_source(module);
    assert!(crate::ssa::verify_operation::is_koven_int(module, element));
    assert!(matches!(
        module.type_kind(target),
        Some(SsaTypeKind::RangeView { .. })
    ));
    verify_program(&program).expect("MoveOnly input synchronous map verifies");
}
