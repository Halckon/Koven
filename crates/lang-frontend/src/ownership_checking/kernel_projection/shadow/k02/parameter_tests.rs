//! SPEC-1475 / 1485：直接调用按已选形参核对 L0131 和 L0135，不能凭类型、实参次序或文件内坐标猜测。
use super::*;
use crate::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    diagnostic::{Diagnostic, DiagnosticDetail, codes},
    source::Span,
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn with_probe(
    caller: &str,
    provider: &str,
    check: impl FnOnce(
        &SourceMap,
        SourceId,
        SourceId,
        &[Diagnostic],
        &dyn Fn(&[Diagnostic]) -> K02Outcome,
    ),
) {
    let mut sources = SourceMap::new();
    let user = sources.add_source("p/caller.ko", caller).unwrap();
    let peer = sources.add_source("p/provider.ko", provider).unwrap();
    let files = vec![
        UnitSourceDescriptor::new("src", "p/caller.ko", user),
        UnitSourceDescriptor::new("src", "p/provider.ko", peer),
    ];
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(sources, files, names).unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, typed)
        .unwrap()
        .into_result()
        .unwrap();
    let decl = snapshot
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "probe")
        .unwrap();
    let ast = snapshot.parsed_files()[0].ast();
    let sites = Declarations::new(&Source {
        ast,
        names: snapshot.names(),
        typed: typed.types(),
        unit: decl.source_unit(),
    });
    let compare = |diagnostics: &[Diagnostic]| {
        let projection =
            project_function(caller, ast, snapshot.names(), typed.types(), decl).unwrap();
        assert_eq!(projection.single().unwrap().blocks.len(), 1);
        compare_projection(
            Ok(projection),
            &collect_frontend_diags(diagnostics, user, 0, caller.len()),
            &owned,
            &sites,
        )
    };
    check(sources, user, peer, owned.diagnostics(), &compare);
}

fn with_labels(sources: &SourceMap, diag: &Diagnostic, labels: &[(Span, &str)]) -> Diagnostic {
    let mut changed = Diagnostic::new(
        sources,
        diag.severity(),
        diag.code(),
        diag.message(),
        diag.primary_span(),
    )
    .unwrap();
    for &(span, role) in labels {
        changed.add_label(sources, span, role).unwrap();
    }
    changed
}

#[test]
fn moved_arguments_identify_the_selected_parameter_across_files() {
    // pair 和 peer 的同名参数占据相同字节区间。两次调用的第二个实参分别交给 left 和 right。
    let provider = "package p
fun pair(own left: Handle, own right: Handle): Unit {}
fun see(h: Handle): Unit {}
fun edit(inout h: Handle): Unit {}";
    let caller = "package p
fun peer(own left: Handle, own right: Handle): Unit {}
class Handle(val id: Int) { deinit() {} }
fun probe(own a: Handle, own b: Handle, own c: Handle): Unit {
    pair(right = a, left = a)
    pair(b, b)
    val x = c
    val y = c
    var d = Handle(4)
    val e = d
    see(d)
    edit(&d)
}";
    with_probe(caller, provider, check_moved_arguments);
}

#[test]
fn grouped_moved_arguments_still_require_the_selected_parameter() {
    let provider = "package p
fun take(own p: Handle): Unit {}
fun see(h: Handle): Unit {}";
    let caller = "package p
class Handle(val id: Int) { deinit() {} }
fun probe(own a: Handle) {
    take(a)
    see(((a)))
    take((a))
}";
    with_probe(caller, provider, |sources, _, peer, original, compare| {
        assert_eq!(
            compare(original),
            K02Outcome::AgreeDiagnostics { rejected_count: 2 }
        );
        for (i, diag) in original.iter().enumerate() {
            assert_eq!(sources.slice(diag.primary_span()).unwrap(), "a");
            let [
                DiagnosticDetail::Label(prior),
                DiagnosticDetail::Label(formal),
            ] = diag.details()
            else {
                panic!("{diag:?}")
            };
            assert_eq!(formal.span().source_id(), peer);
            let mut changed = original.to_vec();
            changed[i] = with_labels(sources, diag, &[(prior.span(), prior.message())]);
            assert!(
                matches!(compare(&changed), K02Outcome::DiagnosticLabelDiffers {index, ..} if index == i)
            );
        }
    });
}

fn check_moved_arguments(
    sources: &SourceMap,
    user: SourceId,
    peer: SourceId,
    original: &[Diagnostic],
    compare: &dyn Fn(&[Diagnostic]) -> K02Outcome,
) {
    assert_eq!(
        compare(original),
        K02Outcome::AgreeDiagnostics { rejected_count: 5 }
    );
    let [named, positional, local, shared, exclusive] = original else {
        panic!("expected four moved arguments and a moved initializer: {original:?}")
    };
    let [
        DiagnosticDetail::Label(history),
        DiagnosticDetail::Label(left),
    ] = named.details()
    else {
        panic!("{named:?}")
    };
    let [_, DiagnosticDetail::Label(right)] = positional.details() else {
        panic!("{positional:?}")
    };
    assert_eq!(local.details().len(), 1);
    assert_eq!(left.message(), "selected parameter declared here");
    assert_eq!(left.span().source_id(), peer);
    assert_eq!(right.span().source_id(), peer);
    assert!(sources.slice(left.span()).unwrap().contains("left"));
    assert!(sources.slice(right.span()).unwrap().contains("right"));
    let other = sources
        .span(user, left.span().start(), left.span().end())
        .unwrap();
    assert_eq!(
        sources.slice(other).unwrap(),
        sources.slice(left.span()).unwrap()
    );

    let moved = (history.span(), history.message());
    let formal = (left.span(), left.message());
    for labels in [
        vec![moved, (right.span(), left.message())],
        vec![moved, (other, left.message())],
        vec![moved],
        vec![moved, formal, formal],
        vec![formal, moved],
        vec![moved, (left.span(), "unrelated declaration")],
    ] {
        let mut altered = original.to_vec();
        altered[0] = with_labels(sources, named, &labels);
        let outcome = compare(&altered);
        assert!(
            matches!(&outcome, K02Outcome::DiagnosticLabelDiffers { index: 0, code, .. }
                if code == codes::USE_AFTER_MOVE),
            "{labels:?}: {outcome:?}"
        );
    }

    // 同一已移出根作为共享或独占实参时，已选声明仍是诊断的一部分。
    let without_formal = |diag: &Diagnostic| {
        let [
            DiagnosticDetail::Label(first),
            DiagnosticDetail::Label(parameter),
        ] = diag.details()
        else {
            panic!("expected history and parameter: {diag:?}")
        };
        assert_eq!(parameter.span().source_id(), peer);
        with_labels(sources, diag, &[(first.span(), first.message())])
    };
    let mut mismatches = Vec::new();
    for (index, diag) in [(3, shared), (4, exclusive)] {
        let mut altered = original.to_vec();
        altered[index] = without_formal(diag);
        mismatches.push(compare(&altered));
    }
    // 后续诊断缺历史位置不能掩盖首条诊断缺形参标签。
    let mut altered = original.to_vec();
    altered[0] = without_formal(named);
    altered[1] = Diagnostic::new(
        sources,
        positional.severity(),
        positional.code(),
        positional.message(),
        positional.primary_span(),
    )
    .unwrap();
    mismatches.push(compare(&altered));
    assert!(
        matches!(
            &mismatches[..],
            [
                K02Outcome::DiagnosticLabelDiffers { index: 3, .. },
                K02Outcome::DiagnosticLabelDiffers { index: 4, .. },
                K02Outcome::DiagnosticLabelDiffers { index: 0, .. }
            ]
        ),
        "{mismatches:?}"
    );
}

#[test]
fn conflicting_arguments_identify_the_active_loan_and_selected_parameter_across_files() {
    for (left, right) in [("left", "right"), ("((left))", "(right)")] {
        check_conflicting_arguments(left, right);
    }
}

fn check_conflicting_arguments(left: &str, right: &str) {
    // inspect 和 pretend 的形参在两文件中完全同位。第一次调用的两个借用均已结束。
    let provider = "package p
fun inspect(inout target: Packet, borrow other: Packet) {}";
    let caller = format!(
        "package p
fun pretend(inout target: Packet, borrow other: Packet) {{}}
class Packet(val seq: Int)
fun probe() {{
    var left = Packet(1)
    var right = Packet(2)
    inspect(&left, right)
    inspect(&left, {left})
    inspect(other = {right}, target = &right)
}}"
    );
    with_probe(
        &caller,
        provider,
        |sources, user, peer, original, compare| {
            assert_eq!(
                compare(original),
                K02Outcome::AgreeDiagnostics { rejected_count: 2 }
            );
            let span = |file, text: &str, part: &str| {
                let start = sources.source_text(file).unwrap().find(text).unwrap()
                    + text.find(part).unwrap();
                sources.span(file, start, start + part.len()).unwrap()
            };
            let other = span(peer, "borrow other: Packet", "borrow other: Packet");
            let target = span(peer, "inout target: Packet", "inout target: Packet");
            let earlier = "inspect(&left, right)";
            for (index, primary, origin, previous, parameter, wrong) in [
                (
                    0,
                    span(user, &format!("{left})"), left),
                    span(user, &format!("&left, {left}"), "&"),
                    span(user, earlier, "&"),
                    other,
                    target,
                ),
                (
                    1,
                    span(user, "&right", "&"),
                    span(user, &format!("other = {right}"), right),
                    span(user, earlier, "right"),
                    target,
                    other,
                ),
            ] {
                let diag = &original[index];
                assert_eq!(diag.code().to_string(), codes::LOAN_CONFLICT);
                assert_eq!(diag.primary_span(), primary);
                let [
                    DiagnosticDetail::Label(first),
                    DiagnosticDetail::Label(second),
                ] = diag.details()
                else {
                    panic!("{diag:?}")
                };
                let loan = (origin, "conflicting loan starts here");
                let formal = (parameter, "selected parameter declared here");
                assert_eq!((first.span(), first.message()), loan);
                assert_eq!((second.span(), second.message()), formal);
                let fake = sources
                    .span(user, parameter.start(), parameter.end())
                    .unwrap();
                assert_eq!(
                    sources.slice(fake).unwrap(),
                    sources.slice(parameter).unwrap()
                );
                for labels in [
                    vec![loan, (wrong, formal.1)],
                    vec![loan, (fake, formal.1)],
                    vec![loan],
                    vec![loan, formal, formal],
                    vec![loan, (parameter, "unrelated declaration")],
                    vec![(origin, "value was moved here"), formal],
                    vec![formal, loan],
                    vec![(previous, loan.1), formal],
                ] {
                    let mut altered = original.to_vec();
                    altered[index] = with_labels(sources, diag, &labels);
                    let outcome = compare(&altered);
                    assert!(
                        matches!(&outcome, K02Outcome::DiagnosticLabelDiffers { index: at, code, .. }
                        if *at == index && code == codes::LOAN_CONFLICT),
                        "{index} {labels:?}: {outcome:?}"
                    );
                }
            }
        },
    );
}
