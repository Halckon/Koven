//! Strict original two-formal controls for the bounded unused Shared block.
use super::*;
use crate::ssa::model::{
    CheckedArithmeticOperator, Definition, EntityId, EntityType, LoanKind, Origin, SsaTypeKind,
    TerminatorKind,
};

pub(super) fn assert_refine(source: &str, arithmetic_source: &str) {
    let mut sources = SourceMap::new();
    let (source_id, file) = parsed(&mut sources, "unused-shared-block.ko", source);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "unused-shared-block.ko", source_id, &file),
        SourceUnitInput::memory_document(source_id, &file),
    ] {
        let inputs = [input];
        let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
        let [decl] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| d.name() == "f")
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact f")
        };
        let (lowered, routes) = observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &types,
                &typed,
                &owned,
                decl.id(),
            )
        });
        let (program, entry) = lowered.expect("ordinary Unit must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(
            function.origin,
            Origin::Source(file.ast().items().get(decl.root()).unwrap().span())
        );
        assert!(routes.contains(&function.name), "{source}: {routes:?}");
        let [scalar @ EntityId::Loan(_), shared @ EntityId::Loan(_)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("two original Borrow formals")
        };
        let scalar_type = function.entity(*scalar).unwrap().ty;
        let shared_type = function.entity(*shared).unwrap().ty;
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target: int,
        } = scalar_type
        else {
            panic!("ordinary Borrow Int")
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target: string,
        } = shared_type
        else {
            panic!("ordinary incoming Borrow String")
        };
        assert_eq!(
            module.type_kind(int),
            Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        );
        assert_eq!(module.type_kind(string), Some(&SsaTypeKind::StringOwner));
        assert_eq!(function.return_types.as_slice(), [int]);
        for (ordinal, data) in function.loans.iter().enumerate() {
            if data.ty.semantic_type() == string {
                // A genuine incoming loan may only be transported as a block
                // parameter, never reborrowed, read, mutated or locally ended.
                assert_eq!(data.ty, shared_type);
                let Definition::BlockParameter { block, index } = data.definition else {
                    panic!("incoming Shared String cannot define a new local loan")
                };
                let actual = function.block(block).unwrap().parameters[index];
                assert!(matches!(actual, EntityId::Loan(loan) if loan.index() == ordinal));
                assert_eq!(function.entity(actual), Some(data));
                assert!(
                    crate::ssa::refine_subset_tests::from_same_producer(function, actual, *shared),
                    "every physical String transport has the original incoming loan as its only root"
                );
            }
        }
        for block in &function.blocks {
            // No nullable/loan branch, local borrow return or range return
            // may use the incoming String through a terminator instead.
            assert!(matches!(
                &block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Branch(_)
                    | TerminatorKind::Conditional { .. }
                    | TerminatorKind::Return { .. }
                    | TerminatorKind::Abort
            ));
        }
        assert!(
            function
                .places
                .iter()
                .chain(&function.values)
                .all(|data| data.ty.semantic_type() != string)
        );
        for inst in &function.instructions {
            assert!(
                inst.operation.entities().into_iter().all(|operand| {
                    function.entity(operand).unwrap().ty.semantic_type() != string
                }),
                "{inst:?}"
            );
            assert!(!matches!(
                inst.operation,
                Operation::Drop { .. } | Operation::DirectCall { .. }
            ));
        }
        let [add] = function
            .instructions
            .iter()
            .filter(|inst| {
                matches!(
                    inst.operation,
                    Operation::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        ..
                    }
                )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual original checked addition")
        };
        let span = add.origin.span();
        assert_eq!(span.source_id(), source_id);
        assert_eq!(sources.slice(span).unwrap(), arithmetic_source);
        let [_, EntityId::Value(failed)] = add.results.as_slice() else {
            panic!("checked result and failure flag")
        };
        let split = function
            .block(add.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap();
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &split.kind
        else {
            panic!("actual checked split")
        };
        assert_eq!(condition, failed);
        assert_ne!(when_true.target, when_false.target);
        assert!(matches!(
            function
                .block(when_true.target)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind,
            TerminatorKind::Abort
        ));
    }
}
