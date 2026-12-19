//! A real synchronous initializer is the only witness for the borrowed range field.
use super::*;
use crate::ssa::verify::VerifyErrorKind;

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
