use super::{AFTER, DURING, whole_call_input::project_with_parameters};
use koven_offline_kernel::{
    Failure,
    input::{Mode, Op, Span},
    ownership::{check_flow, unique_prior_move},
};

fn site(text: &str, prefix: &str, value: &str) -> Span {
    let start = text.find(&format!("{prefix}{value}")).unwrap() + prefix.len();
    Span {
        start,
        end: start + value.len(),
    }
}

#[test]
fn the_second_operand_fails_in_source_order_regardless_of_declaration_order() {
    let signature = "borrow first: Resource, own second: Resource";
    for declaration in [signature, "own second: Resource, borrow first: Resource"] {
        let source = DURING.replace(signature, declaration);
        let borrow = site(&source, "", "borrow first: Resource");
        let own = site(&source, "", "own second: Resource");
        for (left, right, code, formals) in [
            ("first", "second", "LOAN_CONFLICT", [borrow, own]),
            ("second", "first", "LOAN_UNAVAILABLE", [own, borrow]),
        ] {
            let args = format!("{left} = original, {right} = original");
            let text = source.replace("original, original", &args);
            let (input, spans) = project_with_parameters(&text, "transfer").unwrap();
            assert_eq!(spans, formals);
            let first = site(&text, &format!("{left} = "), "original");
            let second = site(&text, &format!("{right} = "), "original");
            assert_eq!(
                check_flow(input),
                Err(Failure::Reject {
                    code,
                    local: 0,
                    span: second,
                    conflict: (code == "LOAN_CONFLICT").then_some(first),
                })
            );
        }
    }
}

#[test]
fn reversed_names_keep_nominal_types_and_the_move_site_of_the_returned_root() {
    let source = AFTER
        .replace(
            "class Resource",
            "class Packet(val id: Int)\nclass Resource",
        )
        .replace("own second: Resource", "own second: Packet")
        .replace("unrelated = Resource", "unrelated = Packet")
        .replace(
            "original, unrelated",
            "second = /* 移交 */ unrelated, first = original",
        );
    let (input, _) = project_with_parameters(&source, "transfer").unwrap();
    let Op::CallUnit {
        callee, arguments, ..
    } = &input.blocks[0].statements[2].op
    else {
        panic!("expected a whole-value call")
    };
    assert_eq!(input.callees[*callee][0].mode, Mode::Own);
    assert_eq!(input.callees[*callee][1].mode, Mode::Shared);
    assert_eq!(arguments[0].local, 1);
    assert_eq!(arguments[1].local, 0);
    assert_eq!(check_flow(input), Ok(()));

    let moved = source
        .replace("transfer(): Resource", "transfer(): Packet")
        .replace("return original", "return unrelated");
    let (input, _) = project_with_parameters(&moved, "transfer").unwrap();
    let prior = site(&moved, "/* 移交 */ ", "unrelated");
    assert_eq!(unique_prior_move(&input), Ok(Some(prior)));
    assert_eq!(
        check_flow(input),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: site(&moved, "return ", "unrelated"),
            conflict: None,
        })
    );
}

#[test]
fn mixed_arguments_still_require_one_borrow_and_one_handoff() {
    let mixed = AFTER.replace("original, unrelated", "original, second = unrelated");
    assert_eq!(
        check_flow(project_with_parameters(&mixed, "transfer").unwrap().0),
        Ok(())
    );
    let field = mixed.replace("borrow first: Resource", "borrow first: Int");
    for other in [
        field.replace("original, second =", "first = original.id, second ="),
        field.replace(
            "original, second = unrelated",
            "second = unrelated, first = original.id",
        ),
        mixed.replace("borrow first", "own first"),
        mixed.replace("own second", "borrow second"),
        mixed.replace("Resource(1)", "Resource(id = 1)"),
    ] {
        super::host::with_source(&other, |_, _, _| Ok(())).unwrap();
        assert!(
            project_with_parameters(&other, "transfer").is_err(),
            "{other}"
        );
    }
}
