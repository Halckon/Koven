//! Authenticated imported loans for String output followed by an owned Int copy.
use super::{Operation, routing::routes_with_sibling};
use crate::ssa::{
    model::{EntityId, EntityType, LoanKind, PlaceAccess, TerminatorKind},
    verify::verify_program,
};

const SUPPORT: &str = r#"
fun bound(label: String, value: Int): Int {
    println(label)
    return value
}
"#;
const CALLER: &str = r#"
import q.bound
fun entry(): Int = bound("source", 7)
"#;

#[test]
fn imported_string_print_before_int_copy_uses_the_exact_incoming_loans() {
    for reverse in [false, true] {
        let (result, routes) = routes_with_sibling(CALLER, SUPPORT, reverse);
        let program = result.expect("ordinary Project Unit");
        verify_program(&program).expect("verified ownership and SSA");
        let function = program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .find(|function| function.name.starts_with("koven.q.bound.d"))
            .expect("the authenticated source callable");
        assert!(routes.contains(&function.name), "{routes:?}");

        let block = function
            .entry_block()
            .and_then(|id| function.block(id))
            .expect("entry block");
        let [EntityId::Loan(label), EntityId::Loan(scalar)] = block.parameters.as_slice() else {
            panic!("two actual ABI loans");
        };
        assert_ne!(label, scalar);
        for loan in [*label, *scalar] {
            assert!(matches!(
                function
                    .entity(EntityId::Loan(loan))
                    .map(|entity| entity.ty),
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                })
            ));
        }
        let Some(term) = &block.terminator else {
            panic!("terminal return");
        };
        let TerminatorKind::Return { values } = &term.kind else {
            panic!("owned Int return");
        };
        let [value] = values.as_slice() else {
            panic!("one result");
        };
        let mut proof = Vec::new();
        for instruction in block
            .instructions
            .iter()
            .map(|&id| function.instruction(id).unwrap())
        {
            match instruction.operation {
                Operation::PrintString { value: loan } => {
                    assert_eq!(loan, *label);
                    proof.push("print");
                }
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } if loan == *scalar => {
                    assert_eq!(instruction.results.as_slice(), &[EntityId::Value(*value)]);
                    proof.push("read");
                }
                Operation::BorrowEnd { loan } if loan == *label || loan == *scalar => {
                    panic!("callee cannot end an imported loan");
                }
                Operation::Drop { .. } => panic!("the body owns no resource"),
                _ => {}
            }
        }
        assert_eq!(proof, ["print", "read"]);
    }
}

#[test]
fn imported_string_double_print_before_int_copy_uses_the_exact_incoming_loans() {
    use super::{analyze, declaration, lower_scalar_unit_with_entry, observe_routing, parsed};
    use crate::ssa::model::{Origin, ScalarConstant};
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };

    // The exact former ordinary Compatibility fixture; neither source is
    // rewritten into an easier shape.
    let extra = SUPPORT.replace("    return value", "    println(label)\n    return value");
    for reverse in [false, true] {
        let mut sources = SourceMap::new();
        let (p, caller_file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{CALLER}"));
        let (q, support_file) = parsed(&mut sources, "q/unused.ko", &format!("package q\n{extra}"));
        let mut inputs = [
            SourceUnitInput::new("root", "p/main.ko", p, &caller_file),
            SourceUnitInput::new("root", "q/unused.ko", q, &support_file),
        ];
        if reverse {
            inputs.reverse();
        }
        let (name_environment, types) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &types);
        let entry = declaration(&names, "p", "entry");
        let bound = declaration(&names, "q", "bound");
        let declared = |id, file: &lang_frontend::parser::ParsedFile, source| {
            let d = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.id() == id)
                .unwrap();
            assert_eq!(d.name_span().source_id(), source);
            let span = file.ast().items().get(d.root()).unwrap().span();
            assert_eq!(span.source_id(), source);
            span
        };
        let caller_span = declared(entry, &caller_file, p);
        let bound_span = declared(bound, &support_file, q);

        let (lowered, routes) = observe_routing(|| {
            lower_scalar_unit_with_entry(&sources, &inputs, &names, &types, &typed, &owned, entry)
        });
        let (program, entry) = lowered.expect("ordinary cross-source Unit");
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let caller = module.function(entry).unwrap();
        assert_eq!(caller.origin, Origin::Source(caller_span));
        let [function] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(bound_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual bound source instance");
        };
        assert!(routes.contains(&function.name), "{routes:?}");
        let [block] = function.blocks.as_slice() else {
            panic!("straight-line borrowed body");
        };
        let [EntityId::Loan(label), EntityId::Loan(scalar)] = block.parameters.as_slice() else {
            panic!("two actual incoming ABI loans");
        };
        assert_ne!(label, scalar);
        let [label_print, second_print, read] = block.instructions.as_slice() else {
            panic!("two prints then return read, without extra cleanup or effects");
        };
        let first = function.instruction(*label_print).unwrap();
        let second = function.instruction(*second_print).unwrap();
        for row in [first, second] {
            assert_eq!(row.operation, Operation::PrintString { value: *label });
            assert_eq!(row.origin.span().source_id(), q);
            assert_eq!(sources.slice(row.origin.span()), Ok("println(label)"));
        }
        assert!(first.origin.span().start() < second.origin.span().start());
        let read = function.instruction(*read).unwrap();
        assert_eq!(
            read.operation,
            Operation::Read {
                source: PlaceAccess::Loan(*scalar)
            }
        );
        assert_eq!(read.origin.span().source_id(), q);
        let [EntityId::Value(value)] = read.results.as_slice() else {
            panic!("the exact copied Int");
        };
        assert!(matches!(&block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.as_slice() == [*value]));
        assert!(!function.instructions.iter().any(|row| matches!(
            row.operation,
            Operation::BorrowEnd { .. } | Operation::Drop { .. }
        )));

        let [call] = caller
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation,
            Operation::DirectCall { callee, .. } if callee == function.id())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual direct call to the source-qualified instance");
        };
        assert_eq!(call.origin.span().source_id(), p);
        assert_eq!(
            sources.slice(call.origin.span()),
            Ok("bound(\"source\", 7)")
        );
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &call.operation
        else {
            panic!("ordinary direct call");
        };
        let [
            actual_label @ EntityId::Loan(_),
            actual_scalar @ EntityId::Loan(_),
        ] = arguments.as_slice()
        else {
            panic!("two actual delivered Shared loans");
        };
        assert_ne!(actual_label, actual_scalar);
        for (&formal, &actual) in block.parameters.iter().zip(arguments) {
            let formal_type = function.entity(formal).unwrap().ty;
            assert!(matches!(
                formal_type,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                }
            ));
            assert_eq!(caller.entity(actual).unwrap().ty, formal_type);
        }
        // Follow each actual argument to its ordinary caller-side temporary, not
        // another same-typed value or merely the declared ABI.
        let producer = |value| {
            let [row] = caller
                .instructions
                .iter()
                .filter(|r| r.results.as_slice() == [value])
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual operand producer");
            };
            row
        };
        let owner = |actual| {
            let begin = producer(actual);
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = begin.operation
            else {
                panic!("caller forms the Shared argument loan");
            };
            let root = producer(EntityId::Place(place));
            let Operation::RootPlace { owner } = root.operation else {
                panic!("caller temporary roots the loan");
            };
            producer(EntityId::Value(owner))
        };
        let text = owner(*actual_label);
        let number = owner(*actual_scalar);
        assert!(
            matches!(&text.operation, Operation::StringLiteral { bytes, .. }
            if bytes.as_slice() == b"source")
        );
        assert_eq!(
            number.operation,
            Operation::Constant(ScalarConstant::Integer(7))
        );
        assert_eq!(text.origin.span().source_id(), p);
        assert_eq!(number.origin.span().source_id(), p);
        assert_eq!(sources.slice(text.origin.span()), Ok("\"source\""));
        assert_eq!(sources.slice(number.origin.span()), Ok("7"));
        // entry(): Int is an ordinary callable, not a public native main
        // wrapper. Verify the complete lowered LLVM module without that wrapper.
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn imported_string_print_int_copy_does_not_admit_an_extra_effect() {
    // Printing a different value or making a third observation remains
    // outside the newly checked two-observation slice.
    for extra in [
        SUPPORT.replace(
            "    return value",
            "    println(\"different\")\n    return value",
        ),
        SUPPORT.replace(
            "    return value",
            "    println(label)\n    println(label)\n    return value",
        ),
    ] {
        for reverse in [false, true] {
            let (result, routes) = routes_with_sibling(CALLER, &extra, reverse);
            let program = result.expect("the existing path still handles the legal program");
            verify_program(&program).expect("verified compatibility program");
            assert!(
                !routes.iter().any(|r| r.starts_with("koven.q.bound.d")),
                "{routes:?}"
            );
        }
    }
}

#[test]
fn imported_string_print_before_int_literal_uses_the_exact_incoming_loan() {
    use crate::ssa::model::ScalarConstant;

    let support = SUPPORT
        .replace(", value: Int", "")
        .replace("return value", "return 7");
    let caller = CALLER.replace(", 7)", ")");
    for reverse in [false, true] {
        let (program, routes) = routes_with_sibling(&caller, &support, reverse);
        let program = program.expect("ordinary Project Unit");
        verify_program(&program).unwrap();
        let function = program
            .modules
            .iter()
            .flat_map(|m| &m.functions)
            .find(|f| f.name.starts_with("koven.q.bound.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let [block] = function.blocks.as_slice() else {
            panic!("straight-line body");
        };
        let [EntityId::Loan(label)] = block.parameters.as_slice() else {
            panic!("actual incoming loan");
        };
        assert!(matches!(
            function.entity(EntityId::Loan(*label)).map(|e| e.ty),
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            })
        ));
        let [print, constant] = block.instructions.as_slice() else {
            panic!("only print and literal; no additional loan ends or drops");
        };
        assert_eq!(
            function.instruction(*print).unwrap().operation,
            Operation::PrintString { value: *label }
        );
        let constant = function.instruction(*constant).unwrap();
        assert_eq!(
            constant.operation,
            Operation::Constant(ScalarConstant::Integer(7))
        );
        let [EntityId::Value(result)] = constant.results.as_slice() else {
            panic!("literal produces an owned Int");
        };
        assert!(matches!(&block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.as_slice() == [*result]));
    }
}
