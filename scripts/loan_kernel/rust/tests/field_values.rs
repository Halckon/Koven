//! 四份原始 .ko 的手写类型化调用。绝对字节锚点也要能切出当前源码的相应 token。
use koven_offline_kernel::field_values::{Field, Input, Outcome, ValueParameter, ValueUse, check};
use koven_offline_kernel::input::{Mode, Span, TypeClass};

const PAIR: usize = 0;
const RESOURCE: usize = 1;
const INT: usize = 2;
const FIRST: usize = 0;
const SECOND: usize = 1;

fn at(source: &str, start: usize, text: &str) -> Span {
    let end = start + text.len();
    assert_eq!(&source[start..end], text);
    Span { start, end }
}

fn pair_input(source: &str, parameters: Vec<ValueParameter>, uses: Vec<ValueUse>) -> Input {
    Input {
        source_len: source.len(),
        types: vec![
            TypeClass::PureMoveOnly,
            TypeClass::PureMoveOnly,
            TypeClass::Copyable,
        ],
        owner: PAIR,
        fields: vec![
            Field {
                owner: PAIR,
                ty: RESOURCE,
                span: at(source, 45, "first"),
            },
            Field {
                owner: PAIR,
                ty: INT,
                span: at(source, 59, "second"),
            },
        ],
        parameters,
        uses,
    }
}

fn own(ty: usize, span: Span) -> ValueParameter {
    ValueParameter {
        ty,
        mode: Mode::Own,
        span,
    }
}

fn argument(field: Option<usize>, parameter: usize, span: Span) -> ValueUse {
    ValueUse {
        field,
        parameter,
        span,
    }
}

#[test]
fn copying_the_second_field_twice_retains_the_whole_pair() {
    let source = include_str!("../../differential_cases/field-move-copyable-read.ko");
    let input = pair_input(
        source,
        vec![own(INT, at(source, 79, "own number: Int"))],
        vec![
            argument(Some(SECOND), 0, at(source, 167, "second")),
            argument(Some(SECOND), 0, at(source, 189, "second")),
        ],
    );
    assert_eq!(check(&input), Ok(Outcome::Retained));
}

#[test]
fn handing_off_the_pair_transfers_the_whole_owner() {
    let source = include_str!("../../differential_cases/field-move-whole-consume.ko");
    let input = pair_input(
        source,
        vec![own(PAIR, at(source, 79, "own item: Pair<Resource, Int>"))],
        vec![argument(None, 0, at(source, 179, "pair"))],
    );
    assert_eq!(check(&input), Ok(Outcome::Transferred));
}

#[test]
fn moving_the_first_field_reports_its_declaration_and_selected_parameter() {
    let source = include_str!(
        "../../../../crates/lang-frontend/tests/fixtures/phase3/structural-fail/partial-move.ko"
    );
    let input = pair_input(
        source,
        vec![own(RESOURCE, at(source, 79, "own item: Resource"))],
        vec![argument(Some(FIRST), 0, at(source, 182, "first"))],
    );
    assert_eq!(
        check(&input),
        Ok(Outcome::Rejected {
            code: "L0132",
            primary: Span {
                start: 182,
                end: 187
            },
            origin: Span { start: 45, end: 50 },
            parameter: Span { start: 79, end: 97 },
        })
    );
}

#[test]
fn reading_after_handoff_reports_the_whole_move_and_current_parameter() {
    let source = include_str!("../../differential_cases/field-move-read-after-consume.ko");
    let input = pair_input(
        source,
        vec![
            own(PAIR, at(source, 79, "own item: Pair<Resource, Int>")),
            own(INT, at(source, 130, "own value: Int")),
        ],
        vec![
            argument(None, 0, at(source, 212, "pair")),
            argument(Some(SECOND), 1, at(source, 234, "second")),
        ],
    );
    assert_eq!(
        check(&input),
        Ok(Outcome::Rejected {
            code: "L0131",
            primary: Span {
                start: 234,
                end: 240
            },
            origin: Span {
                start: 212,
                end: 216
            },
            parameter: Span {
                start: 130,
                end: 144
            },
        })
    );
}
