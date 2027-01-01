//! Actual ordinary Shared receiver and original scalar field result.
//! The previous strict observer already authenticates the caller and selected member.
use crate::ssa::{
    model::{
        EntityId, EntityType, Function, LoanKind, Module, Operation, Origin, Program,
        ScalarConstant, SsaTypeKind, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::source::Span;

fn exact_field_body(
    module: &Module,
    method: &Function,
    body: Span,
    ordinal: usize,
    field_count: usize,
) -> Option<()> {
    let [block] = method.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(receiver)] = block.parameters.as_slice() else {
        return None;
    };
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = method.entity(EntityId::Loan(*receiver))?.ty
    else {
        return None;
    };
    let SsaTypeKind::HeapOwner {
        payload: Some(payload),
        boxed: false,
        ..
    } = module.type_kind(target)?
    else {
        return None;
    };
    let SsaTypeKind::Aggregate { fields, .. } = module.type_kind(*payload)? else {
        return None;
    };
    if fields.len() != field_count {
        return None;
    }
    let field_ty = fields.get(ordinal)?;
    if module.type_kind(*field_ty)
        != Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        })
    {
        return None;
    }
    let [read] = method.instructions.as_slice() else {
        return None;
    };
    if read.origin != Origin::Source(body)
        || read.block != block.id
        || block.instructions.as_slice() != [read.id]
        || read.operation
            != (Operation::HeapFieldRead {
                receiver: *receiver,
                field: ordinal,
            })
    {
        return None;
    }
    let [EntityId::Value(result)] = read.results.as_slice() else {
        return None;
    };
    let term = block.terminator.as_ref()?;
    (method.entity(EntityId::Value(*result))?.ty == EntityType::Value(*field_ty)
        && term.abort.is_none()
        && matches!(&term.kind, TerminatorKind::Return { values } if values.as_slice() == [*result]))
        .then_some(())
}

pub(super) fn assert_exact_member(
    program: &mut Program,
    method_at: Span,
    body_at: Span,
) -> (String, usize, usize) {
    assert_exact_member_at(program, method_at, body_at, 0, 1)
}

fn assert_exact_member_at(
    program: &mut Program,
    method_at: Span,
    body_at: Span,
    ordinal: usize,
    field_count: usize,
) -> (String, usize, usize) {
    let [method] = program
        .modules
        .iter()
        .flat_map(|m| &m.functions)
        .filter(|f| f.origin == Origin::Source(method_at))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact actual source member")
    };
    let method_id = method.id();
    let module_id = method_id.module();
    let module = program.module(module_id).unwrap();
    exact_field_body(module, method, body_at, ordinal, field_count)
        .expect("sole actual imported Shared read -> Return, no End or Drop");
    let key = (method.name.clone(), method_at.start(), method_at.end());
    let previous = method.instructions[0].operation.clone();
    // A wrong same-typed sibling ordinal is valid SSA but not the
    // original source projection. This mutation matters only with two fields.
    let Operation::HeapFieldRead { receiver, .. } = &previous else {
        panic!("actual read");
    };
    let EntityType::Loan { target, .. } = method.entity(EntityId::Loan(*receiver)).unwrap().ty
    else {
        panic!("actual receiver");
    };
    let SsaTypeKind::HeapOwner {
        payload: Some(payload),
        ..
    } = module.type_kind(target).unwrap()
    else {
        panic!("actual owner");
    };
    let SsaTypeKind::Aggregate { fields, .. } = module.type_kind(*payload).unwrap() else {
        panic!("actual payload");
    };
    if fields.len() == 2 {
        program.modules[module_id.index()]
            .function_mut(method_id)
            .unwrap()
            .instructions[0]
            .operation = Operation::HeapFieldRead {
            receiver: *receiver,
            field: 1 - ordinal,
        };
        verify_program(program).expect("same-typed sibling read remains ordinary-verifier-valid");
        let physical = program.module(module_id).unwrap();
        assert!(
            exact_field_body(
                physical,
                physical.function(method_id).unwrap(),
                body_at,
                ordinal,
                field_count,
            )
            .is_none()
        );
    }
    // A legal SSA function can instead return an Int constant through the same
    // result slot. The independent source/body oracle must reject that mutation.
    program.modules[module_id.index()]
        .function_mut(method_id)
        .unwrap()
        .instructions[0]
        .operation = Operation::Constant(ScalarConstant::Integer(9));
    verify_program(program).expect("constant replacement remains ordinary-verifier-valid");
    let module = program.module(module_id).unwrap();
    assert!(
        exact_field_body(
            module,
            module.function(method_id).unwrap(),
            body_at,
            ordinal,
            field_count,
        )
        .is_none()
    );
    program.modules[module_id.index()]
        .function_mut(method_id)
        .unwrap()
        .instructions[0]
        .operation = previous;
    verify_program(program).expect("restore exact actual member");
    let module = program.module(module_id).unwrap();
    exact_field_body(
        module,
        module.function(method_id).unwrap(),
        body_at,
        ordinal,
        field_count,
    )
    .unwrap();
    key
}

#[test]
fn d10_peer_member_keeps_wider_scalar_getter_controls() {
    use crate::{
        llvm::render_verified_program_with_entry,
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::unit_lower::compatibility_census::observe,
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        parser::{Item, NameMarker},
    };

    // The approved finite adjacent shapes and their still wider controls.
    let body = r#"class Peer(val id: Int) { fun number(): Int = this.id }
fun main(): Unit { val p = Peer(7); val n = p.number(); println("${n}") }
"#;
    let two = body
        .replace("val id: Int", "val id: Int, val extra: Int")
        .replace("Peer(7)", "Peer(7, 8)");
    let sibling = body.replace("= this.id }", "= this.id; fun other(): Int = 0 }");
    let cases = [
        (body.to_owned(), "this.id", 0, "refine"),
        (
            body.replace("class Peer", "public class Peer"),
            "this.id",
            0,
            "refine",
        ),
        (
            body.replace("fun number()", "public fun number()"),
            "this.id",
            0,
            "refine",
        ),
        (
            body.replace("class Peer", "public class Peer")
                .replace("fun number()", "public fun number()"),
            "this.id",
            0,
            "refine",
        ),
        (two.clone(), "this.id", 0, "refine"),
        (
            two.replace("this.id", "this.extra"),
            "this.extra",
            1,
            "refine",
        ),
        (sibling, "this.id", 0, "refine"),
        (
            two.replace("val extra: Int", "var extra: Int"),
            "this.id",
            0,
            "compatibility",
        ),
        (
            two.replace("val extra: Int", "val extra: Int, val third: Int")
                .replace("Peer(7, 8)", "Peer(7, 8, 9)"),
            "this.id",
            0,
            "compatibility",
        ),
        (
            two.replace("= this.id }", "= this.id; fun other(): Int = 0 }"),
            "this.id",
            0,
            "compatibility",
        ),
        (
            body.replace("= this.id }", "= this.id; fun other(): Int = 1 }"),
            "this.id",
            0,
            "compatibility",
        ),
    ];
    for (raw, projection, ordinal, route) in cases {
        let text = format!("package test\n{raw}");
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("test/peer-member.ko", &text).expect("legal adjacent source");
            unit.assert_frontend_clean();
            let source_id = unit.parsed().source_id();
            assert_eq!(unit.sources().source_text(source_id), Ok(text.as_str()));
            let [method_at] = unit
                .parsed()
                .ast()
                .items()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Item::Function {
                        name: NameMarker::Present(at),
                        ..
                    } if unit.sources().slice(*at) == Ok("number") => Some(node.span()),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual adjacent method")
            };
            let entry = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe(|| unit.lower_entry(entry));
            let (mut program, entry) =
                lowered.expect("adjacent source retains legal ordinary lowering");
            verify_program(&program).unwrap();
            render_verified_program_with_entry(&program, entry).unwrap();
            let [method] = program
                .modules
                .iter()
                .flat_map(|m| &m.functions)
                .filter(|f| f.origin == Origin::Source(method_at))
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual adjacent emitted member")
            };
            let key = (method.name.clone(), method_at.start(), method_at.end());
            let actual = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(actual, [route], "finite ordinary getter admission: {text}");
            if route == "refine" {
                let [body_at] = unit
                    .parsed()
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(_, node)| {
                        (unit.sources().slice(node.span()) == Ok(projection)).then_some(node.span())
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one source-qualified field read");
                };
                assert_exact_member_at(
                    &mut program,
                    method_at,
                    body_at,
                    ordinal,
                    if text.contains("val extra: Int") {
                        2
                    } else {
                        1
                    },
                );
            }
        }
    }
}
