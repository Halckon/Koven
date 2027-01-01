//! Source-authored numberOf helper: exact imported Shared forwarding and wider controls.
use crate::ssa::{
    model::{
        EntityId, EntityType, Function, LoanKind, Module, Operation, Origin, Program,
        ScalarConstant, SsaTypeKind, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::source::Span;

fn exact_forward(
    module: &Module,
    helper: &Function,
    member: &Function,
    call_at: Span,
) -> Option<()> {
    let [block] = helper.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(incoming)] = block.parameters.as_slice() else {
        return None;
    };
    let [member_block] = member.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(receiver)] = member_block.parameters.as_slice() else {
        return None;
    };
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = helper.entity(EntityId::Loan(*incoming))?.ty
    else {
        return None;
    };
    if member.entity(EntityId::Loan(*receiver))?.ty
        != (EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        })
        || !matches!(
            module.type_kind(target)?,
            SsaTypeKind::HeapOwner { boxed: false, .. }
        )
    {
        return None;
    }
    // An ordinary incoming loan is forwarded as-is. No local reborrow, End,
    // owner Drop, alternate dispatch, or extra effect is allowed in this body.
    let [call] = helper.instructions.as_slice() else {
        return None;
    };
    if call.block != block.id
        || block.instructions.as_slice() != [call.id]
        || call.origin != Origin::Source(call_at)
        || !matches!(&call.operation, Operation::DirectCall { callee, receiver: Some(EntityId::Loan(actual)), arguments } if *callee == member.id() && actual == incoming && arguments.is_empty())
    {
        return None;
    }
    let [EntityId::Value(result)] = call.results.as_slice() else {
        return None;
    };
    let EntityType::Value(ty) = helper.entity(EntityId::Value(*result))?.ty else {
        return None;
    };
    let term = block.terminator.as_ref()?;
    (module.type_kind(ty) == Some(&SsaTypeKind::Integer { bits: 32, signed: true })
        && term.abort.is_none()
        && matches!(&term.kind, TerminatorKind::Return { values } if values.as_slice() == [*result]))
        .then_some(())
}

pub(super) fn assert_exact_helper(
    program: &mut Program,
    helper_at: Span,
    member_at: Span,
    call_at: Span,
) -> (String, usize, usize) {
    let find = |span| {
        let [function] = program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .filter(|f| f.origin == Origin::Source(span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one source-qualified helper/member {span:?}")
        };
        function.id()
    };
    let helper_id = find(helper_at);
    let member_id = find(member_at);
    assert_ne!(helper_id, member_id);
    assert_eq!(helper_id.module(), member_id.module());
    let module_id = helper_id.module();
    let module = program.module(module_id).unwrap();
    let helper = module.function(helper_id).unwrap();
    let member = module.function(member_id).unwrap();
    exact_forward(module, helper, member, call_at)
        .expect("actual source-bound Shared entry-loan direct call -> Int Return");
    let key = (helper.name.clone(), helper_at.start(), helper_at.end());
    println!(
        "actual helper physical direct call={:?}",
        helper.instructions[0]
    );
    let previous = helper.instructions[0].operation.clone();
    // Same result type is insufficient evidence for preserving the actual member call.
    program.modules[module_id.index()]
        .function_mut(helper_id)
        .unwrap()
        .instructions[0]
        .operation = Operation::Constant(ScalarConstant::Integer(9));
    verify_program(program)
        .expect("same-type constant replacement remains ordinary-verifier-valid");
    let module = program.module(module_id).unwrap();
    assert!(
        exact_forward(
            module,
            module.function(helper_id).unwrap(),
            module.function(member_id).unwrap(),
            call_at
        )
        .is_none()
    );
    program.modules[module_id.index()]
        .function_mut(helper_id)
        .unwrap()
        .instructions[0]
        .operation = previous;
    verify_program(program).expect("restore actual helper");
    let module = program.module(module_id).unwrap();
    exact_forward(
        module,
        module.function(helper_id).unwrap(),
        module.function(member_id).unwrap(),
        call_at,
    )
    .unwrap();
    key
}

#[test]
fn d10_numberof_keeps_wider_getter_controls() {
    use crate::{
        llvm::render_verified_program_with_entry,
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::unit_lower::compatibility_census::observe,
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        parser::{Item, NameMarker},
    };

    let body = r#"class Peer(val id: Int) { fun number(): Int = this.id }
fun numberOf(p: Peer): Int = p.number()
fun main(): Unit { val p = Peer(7); val n = numberOf(p); println("${n}") }
"#;
    let two = body
        .replace("val id: Int", "val id: Int, val extra: Int")
        .replace("Peer(7)", "Peer(7, 8)");
    let sibling = body
        .replace("= this.id }", "= this.id; fun other(): Int = 0 }")
        .replace(
            r#"println("${n}") }"#,
            r#"println("${n}"); val sibling = p.other(); println("${sibling}") }"#,
        );
    let cases = [
        (body.to_owned(), "refine", false),
        (two.clone(), "refine", false),
        (two.replace("this.id", "this.extra"), "refine", false),
        (sibling, "refine", true),
        (
            two.replace("val extra: Int", "var extra: Int"),
            "compatibility",
            false,
        ),
        (
            two.replace("val extra: Int", "val extra: Int, val third: Int")
                .replace("Peer(7, 8)", "Peer(7, 8, 9)"),
            "compatibility",
            false,
        ),
        (
            two.replace("= this.id }", "= this.id; fun other(): Int = 0 }"),
            "compatibility",
            false,
        ),
        (
            body.replace("= this.id }", "= this.id; fun other(): Int = 1 }"),
            "compatibility",
            false,
        ),
    ];
    for (raw, route, has_sibling) in cases {
        let text = format!("package test\n{raw}");
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("test/numberof.ko", &text).expect("legal adjacent source");
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text.as_str())
            );
            let [helper_at] = unit
                .parsed()
                .ast()
                .items()
                .iter()
                .filter_map(|(_, node)| match node.payload() {
                    Item::Function {
                        name: NameMarker::Present(at),
                        ..
                    } if unit.sources().slice(*at) == Ok("numberOf") => Some(node.span()),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual adjacent helper");
            };
            let entry = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe(|| unit.lower_entry(entry));
            let (mut program, entry) =
                lowered.expect("adjacent source retains legal ordinary lowering");
            verify_program(&program).unwrap();
            render_verified_program_with_entry(&program, entry).unwrap();
            let [helper] = program
                .modules
                .iter()
                .flat_map(|m| &m.functions)
                .filter(|f| f.origin == Origin::Source(helper_at))
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual adjacent emitted helper");
            };
            let key = (helper.name.clone(), helper_at.start(), helper_at.end());
            let actual = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(actual, [route], "finite ordinary helper admission: {text}");
            if route == "refine" {
                let find_span = |name| {
                    let [span] = unit
                        .parsed()
                        .ast()
                        .items()
                        .iter()
                        .filter_map(|(_, node)| match node.payload() {
                            Item::Function {
                                name: NameMarker::Present(at),
                                ..
                            } if unit.sources().slice(*at) == Ok(name) => Some(node.span()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one source member {name}")
                    };
                    span
                };
                let [call_at] = unit
                    .parsed()
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(_, node)| {
                        (unit.sources().slice(node.span()) == Ok("p.number()"))
                            .then_some(node.span())
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual call");
                };
                let member_at = find_span("number");
                assert_exact_helper(&mut program, helper_at, member_at, call_at);
                if has_sibling {
                    let sibling_at = find_span("other");
                    let find = |span| {
                        let [function] = program
                            .modules
                            .iter()
                            .flat_map(|module| &module.functions)
                            .filter(|f| f.origin == Origin::Source(span))
                            .collect::<Vec<_>>()[..]
                        else {
                            panic!("one emitted actor");
                        };
                        function.id()
                    };
                    let helper_id = find(helper_at);
                    let member = find(member_at);
                    let sibling = find(sibling_at);
                    let module_id = helper_id.module();
                    let module = program.module(module_id).unwrap();
                    let old = module.function(helper_id).unwrap().instructions[0]
                        .operation
                        .clone();
                    let Operation::DirectCall {
                        receiver,
                        arguments,
                        ..
                    } = old.clone()
                    else {
                        panic!("one call");
                    };
                    program.modules[module_id.index()]
                        .function_mut(helper_id)
                        .unwrap()
                        .instructions[0]
                        .operation = Operation::DirectCall {
                        callee: sibling,
                        receiver,
                        arguments,
                    };
                    verify_program(&program)
                        .expect("same signature sibling call is ordinary-verifier-valid");
                    let module = program.module(module_id).unwrap();
                    assert!(
                        exact_forward(
                            module,
                            module.function(helper_id).unwrap(),
                            module.function(member).unwrap(),
                            call_at
                        )
                        .is_none()
                    );
                    program.modules[module_id.index()]
                        .function_mut(helper_id)
                        .unwrap()
                        .instructions[0]
                        .operation = old;
                    verify_program(&program).unwrap();
                }
            }
        }
    }
}
