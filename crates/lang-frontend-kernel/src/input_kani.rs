//! `lang-frontend-kernel::input` 核心不变式有界形式化证明（Kani）：
//! 1. `Local::replaceable`：仅可变且根能力为 `Owned | Exclusive` 时为真；
//! 2. `Argument::element_target_root`：返回 `Some(name)` 当且仅当无字段、非 receiver 且 `name` 为
//!    `span` 的真非空前缀；
//! 3. `validate_field_table`（单声明边界）：越界、空区间、非法 `owner`/`ty` 类型下标必被拒绝，
//!    合法声明必通过；
//! 4. `ElementIndex` 与 `Span` 全序不变量：反射性、反对称性与传递性对任意符号值恒成立。

use super::{
    Argument, DuplicateFields, ElementIndex, Field, FieldAccess, FieldPlace, Local, Root, Span,
    validate_field_table,
};

#[kani::proof]
fn input_local_replaceable_exact() {
    let mutable: bool = kani::any();
    let root_code: u8 = kani::any();
    kani::assume(root_code < 4);
    let root = match root_code {
        0 => Root::Owned,
        1 => Root::Exclusive,
        2 => Root::Shared,
        _ => Root::Captured,
    };
    let local = Local {
        ty: kani::any(),
        mutable,
        scoped: kani::any(),
        root,
    };
    let expected = mutable && matches!(root, Root::Owned | Root::Exclusive);
    assert_eq!(local.replaceable(), expected);
}

#[kani::proof]
fn input_argument_element_target_root_bounds() {
    let span_start: usize = kani::any();
    let span_end: usize = kani::any();
    let name_start: usize = kani::any();
    let name_end: usize = kani::any();
    let has_name: bool = kani::any();
    let has_field: bool = kani::any();
    let receiver: bool = kani::any();

    kani::assume(span_start <= 16 && span_end <= 16 && name_start <= 16 && name_end <= 16);

    let field = has_field.then_some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: Span { start: 0, end: 1 },
        },
        access: FieldAccess::ReadOnly,
    });
    let arg = Argument {
        local: 0,
        span: Span {
            start: span_start,
            end: span_end,
        },
        field,
        element: None,
        receiver,
        name: has_name.then_some(Span {
            start: name_start,
            end: name_end,
        }),
    };

    let got = arg.element_target_root();
    let expected_some = has_name
        && !has_field
        && !receiver
        && name_start == span_start
        && name_start < name_end
        && name_end < span_end;
    assert_eq!(got.is_some(), expected_some);
    if let Some(n) = got {
        assert_eq!(n.start, span_start);
        assert!(n.start < n.end && n.end < span_end);
    }
}

#[kani::proof]
#[kani::unwind(3)]
fn input_validate_field_table_single_entry_bounds_exact() {
    let source_len: usize = kani::any();
    let type_count: usize = kani::any();
    let owner: usize = kani::any();
    let ty: usize = kani::any();
    let start: usize = kani::any();
    let end: usize = kani::any();
    let allow_identical: bool = kani::any();

    let field = Field {
        owner,
        ty,
        span: Span { start, end },
    };
    let dups = if allow_identical {
        DuplicateFields::AllowIdentical
    } else {
        DuplicateFields::Reject
    };
    let entries = [(field, Some(FieldAccess::Inline))];
    let res = validate_field_table(source_len, type_count, dups, entries.into_iter());
    let expected = owner < type_count && ty < type_count && start < end && end <= source_len;
    assert_eq!(res.is_ok(), expected);
}

#[kani::proof]
fn input_element_index_and_span_total_order() {
    let mk_idx = || {
        let known: bool = kani::any();
        if known {
            let v: i128 = kani::any();
            ElementIndex::Known(v)
        } else {
            ElementIndex::Unknown
        }
    };
    let a = mk_idx();
    let b = mk_idx();
    let c = mk_idx();

    // 反射性
    assert!(a == a && !(a < a));
    // 反对称性
    if a <= b && b <= a {
        assert_eq!(a, b);
    }
    // 传递性
    if a <= b && b <= c {
        assert!(a <= c);
    }

    // Span 字典序传递性
    let s1 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let s2 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let s3 = Span {
        start: kani::any(),
        end: kani::any(),
    };
    if s1 <= s2 && s2 <= s3 {
        assert!(s1 <= s3);
    }
}

#[kani::proof]
fn input_argument_element_target_root_rejects_whole_or_shifted_name() {
    let start: usize = kani::any();
    let end: usize = kani::any();
    kani::assume(start < end && end < 32);
    let span = Span { start, end };

    // name == span（非真前缀）必返回 None。
    let whole = Argument {
        local: 0,
        span,
        field: None,
        element: None,
        receiver: false,
        name: Some(span),
    };
    assert_eq!(whole.element_target_root(), None);

    // name 起点不等于 span 起点必返回 None。
    let shifted = Argument {
        local: 0,
        span,
        field: None,
        element: None,
        receiver: false,
        name: Some(Span {
            start: start + 1,
            end,
        }),
    };
    assert_eq!(shifted.element_target_root(), None);
}

#[kani::proof]
fn input_span_ord_is_exact_lexicographic() {
    let a = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let b = Span {
        start: kani::any(),
        end: kani::any(),
    };
    let lex_lt = a.start < b.start || (a.start == b.start && a.end < b.end);
    assert_eq!(a < b, lex_lt);
    assert_eq!(a == b, a.start == b.start && a.end == b.end);
}

#[kani::proof]
fn input_element_index_known_order_and_unknown_extremum() {
    let a: i128 = kani::any();
    let b: i128 = kani::any();
    let ka = ElementIndex::Known(a);
    let kb = ElementIndex::Known(b);
    let u = ElementIndex::Unknown;

    assert_eq!(ka < kb, a < b);
    assert_eq!(ka == kb, a == b);
    assert!(ka < u);
    assert!(kb < u);
    assert!(u == u && !(u < u) && !(u < ka));
}

#[kani::proof]
fn input_local_replaceable_false_for_shared_and_captured_regardless_of_mutability() {
    let root = if kani::any() {
        Root::Shared
    } else {
        Root::Captured
    };
    let local = Local {
        ty: kani::any(),
        mutable: kani::any(),
        scoped: kani::any(),
        root,
    };
    assert!(!local.replaceable());
}

/// 空字段表在任意 `source_len`、`type_count` 与重复策略下，`validate_field_table` 恒返回 `Ok`。
#[kani::proof]
#[kani::unwind(3)]
fn input_validate_field_table_empty_always_ok() {
    let source_len: usize = kani::any();
    let type_count: usize = kani::any();
    let dups = if kani::any() {
        DuplicateFields::AllowIdentical
    } else {
        DuplicateFields::Reject
    };
    let entries: [(Field, Option<FieldAccess>); 0] = [];
    assert!(validate_field_table(source_len, type_count, dups, entries.into_iter()).is_ok());
}
