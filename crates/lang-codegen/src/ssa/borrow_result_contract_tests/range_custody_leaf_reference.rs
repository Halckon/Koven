//! Reference ABI and bodies for closed range custody callees.
use super::{SourceMap, SourceUnitInput, standard_environments};

const CLOSED_LEAVES: &str =
    "fun id(xs:List<Int>):borrow List<Int> from xs=xs\nfun read(v:View<Int>):Unit{}\n";

#[test]
fn ordinary_lowering_proves_the_closed_leaf_reference_bodies() {
    use crate::ssa::{
        model::{
            EntityId, EntityType, LoanKind, SequentialContainerKind, SsaTypeKind, TerminatorKind,
        },
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    // This exercises these declarations through ordinary lowering; it does
    // not prove that a composed DirectRange caller is admitted.
    let mut sources = SourceMap::new();
    let text = format!("package p\n{CLOSED_LEAVES}");
    let (id, file) = parsed(&mut sources, "p/leaves.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/leaves.ko", id, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    for name in ["id", "read"] {
        let (program, entry) = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", name),
        )
        .expect("ordinary Unit can lower this concrete leaf");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let leaf = module.function(entry).unwrap();
        let [block] = leaf.blocks.as_slice() else {
            panic!("one direct entry")
        };
        let [EntityId::Loan(formal)] = block.parameters.as_slice() else {
            panic!("one concrete shared parameter");
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = leaf.entity(EntityId::Loan(*formal)).unwrap().ty
        else {
            panic!("shared loan")
        };
        let list = if name == "id" {
            assert_eq!(leaf.borrow_return, Some(0));
            assert_eq!(leaf.return_types.as_slice(), &[target]);
            assert_eq!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::BorrowReturn { loan: *formal }
            );
            target
        } else {
            assert!(leaf.borrow_return.is_none() && leaf.return_types.is_empty());
            assert_eq!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { values: vec![] }
            );
            let SsaTypeKind::RangeView { source } = module.types[target.index()] else {
                panic!("View metadata")
            };
            source
        };
        assert!(matches!(
            module.types[list.index()],
            SsaTypeKind::SequentialContainer {
                kind: SequentialContainerKind::List,
                ..
            }
        ));
        assert!(
            block.instructions.is_empty(),
            "no extra owner or loan in a closed leaf body"
        );
    }
}
