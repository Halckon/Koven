//! 带下标的辅助借用不能掩盖局部初始化时更早的借用或移出错误。
use super::{Failure, PREFIX, Span, assert_locations, shadow};

#[test]
fn shadow_indexed_field_delivery_respects_root_access_and_source_order() {
    let prefix = PREFIX.replace("inner: Box1", "inner: Box1, val other: Box1");
    let partial = ("L0132", "MOVE_COMPONENT");
    let gone = ("L0131", "LOAN_UNAVAILABLE");
    let borrowed = ("L0133", "MOVE_BORROWED");
    for (root, prior, args, name, (expected, kernel)) in [
        ("own ", "", "w.inner, w.other", "other", partial),
        ("own ", "", "z.other, w.inner", "inner", partial),
        ("own ", "", "y=w.inner, x=w.other", "inner", partial),
        ("own ", "", "y=w.inner, x=w.inner", "inner", partial),
        ("own ", "takeWrap(w); ", "w.inner, w.inner", "inner", gone),
        ("own ", "takeWrap(w); ", "(w).inner, w.other", "inner", gone),
        ("own ", "takeWrap(z); ", "z.other, w.inner", "other", gone),
        (
            "own ",
            "takeWrap(w); ",
            "z.other, w.inner",
            "inner",
            ("L0131", "MOVE_UNAVAILABLE"),
        ),
        ("", "", "w.inner, w.other", "other", borrowed),
        ("inout ", "", "w.inner, w.other", "other", borrowed),
    ] {
        let text = format!(
            "{prefix}fun left(x: Box1, own y: Box1): Box1 = Box1(\"v\")\n\
             fun bad(a: Box1, xs: List<Box1>, {root}w: Wrap, own z: Wrap): borrow String from a {{ \
             {prior}val b = left({args}); return pick(xs[0], b) }}"
        );
        let start = text.rfind(args).unwrap() + args.find(name).unwrap();
        let span = Span {
            start,
            end: start + name.len(),
        };
        for (projection, owned) in shadow(&text) {
            let first = &owned.diagnostics()[0];
            assert_eq!(first.code().to_string(), expected, "{text}");
            let primary = first.primary_span();
            assert_eq!((primary.start(), primary.end()), (span.start, span.end));
            let verdict = projection.unwrap().check();
            let Err(Failure::Reject {
                code,
                span: at,
                conflict,
                ..
            }) = verdict
            else {
                panic!("{text}: {verdict:?}");
            };
            assert_eq!((code, at, conflict), (kernel, span, None), "{text}");
        }
    }
}

#[test]
fn shadow_indexed_field_conflict_cannot_hide_an_earlier_unavailable_argument() {
    let text = format!(
        "{PREFIX}fun make(x: Box1, y: Box1, own z: Box1): Box1 = Box1(\"v\")\n\
         fun bad(a: Box1, xs: List<Box1>, own w: Wrap, own prior: Box1): borrow String from a {{ \
         take(prior); val b = make(prior, w.inner, w.inner); return pick(xs[0], b) }}"
    );
    let prior = |start| Span {
        start,
        end: start + "prior".len(),
    };
    let at = prior(text.rfind("prior").unwrap());
    let moved = prior(text.find("prior)").unwrap());
    for (projection, owned) in shadow(&text) {
        let [first, conflict, origin] = owned.diagnostics() else {
            panic!("{:?}", owned.diagnostics());
        };
        assert_eq!(first.code().to_string(), "L0131");
        assert_locations(first, at, moved);
        assert_eq!(conflict.code().to_string(), "L0135");
        assert_eq!(origin.code().to_string(), "L0162");
        assert_eq!(
            projection.unwrap().check(),
            Err(Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                local: 3,
                span: at,
                conflict: None,
            })
        );
    }
}

#[test]
fn shadow_indexed_field_proof_is_limited_to_direct_initializers() {
    let basic = "val b = left(w.inner, w.inner)";
    let pick = "pick(xs[0], b)";
    for (setup, returned) in [
        ("val b = wrap(w.inner, w.inner)", pick),
        ("val b = left(copyOf(w.inner), w.inner)", pick),
        ("val b = left(w.inner, d.wrap.inner)", pick),
        ("val b = number(w.inner, d.n)", pick),
        ("val b = ownField(w.inner)", pick),
        ("val b = copyOf(left(w.inner, w.inner))", pick),
        ("left(w.inner, w.inner); val b = copyOf(a)", pick),
        (
            "borrow val alias = w; val b = left(alias.inner, w.inner)",
            pick,
        ),
        (
            "val keep = { w.inner.v }; val b = left(w.inner, w.inner); keep()",
            pick,
        ),
        (basic, "pick(source=xs[0], aux=b)"),
    ] {
        let text = format!(
            "{PREFIX}class Deep(val wrap: Wrap, val n: Int)\n\
             fun left(x: Box1, own y: Box1): Box1 = Box1(\"v\")\n\
             fun number(x: Box1, own y: Int): Box1 = Box1(\"v\")\n\
             fun ownField(own x: Box1): Box1 = Box1(\"v\")\n\
             fun wrap(x: Box1?, own y: Box1): Box1 = Box1(\"v\")\n\
             fun bad(a: Box1, xs: List<Box1>, own w: Wrap, own d: Deep): borrow String from a {{ \
             {setup}; return {returned} }}"
        );
        for (projection, _) in shadow(&text) {
            assert_eq!(
                projection.err().as_deref(),
                Some("general: borrowed result without a proven source"),
                "{text}"
            );
        }
    }
}
