//! D10-R04 same-object public Project observations of derived callers.
//! Original standalone Unit cleanup is independently checked in the CG tests.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectRoute, ProjectSourceRole, SourceEvidence,
};
use lang_frontend::{
    name_resolution::SourceUnitId,
    source::{SourceId, Span},
    type_checking::UnitCallableTarget,
};

mod fixture {
    include!("../../../lang-codegen/src/ssa/unit_lower/compatibility_census/r04_source.rs");
}
use fixture::Kind;

impl Kind {
    fn driver(self) -> &'static str {
        match self {
            Self::Node => {
                r#"fun main(): Unit { val result = f(Node(), Node(), Node()); println("kept") }"#
            }
            Self::String => {
                r#"fun main(): Unit { val text = "base"; println(f("unused".clone(), text)); println(text) }"#
            }
        }
    }
    fn call(self) -> &'static str {
        match self {
            Self::Node => "f(Node(), Node(), Node())",
            Self::String => r#"f("unused".clone(), text)"#,
        }
    }
    fn project(self) -> String {
        let original = self.original();
        let raw = format!("{original}\n{}", self.driver());
        // Derived Node source 153 B 3b138d5e8b239ed7964791c45b6670e658a36e6fdb6676ab092917f970199b00,
        // packaged 165 B d4b3bce29c55be385ed924b0889aa4a15d1e6818e18e6f812a893cfd1a79ab07.
        // Derived String source 150 B a6b065ac35d3fe1b6275b7e10acb489244b02875e09195a7b030d4ddd360e4f0,
        // packaged 162 B 59d85ee37deefdfc7c09d1606402ecd51aa59872c1682f1a180c7cac805ce59c.
        assert_eq!(
            raw.len(),
            match self {
                Self::Node => 153,
                Self::String => 150,
            }
        );
        raw
    }
    fn stdout(self) -> &'static [u8] {
        match self {
            // Empty Node stdout proves reachability only, not destructor identity.
            Self::Node => b"kept\n",
            Self::String => b"basex\nbase\n",
        }
    }
}

fn exact(span: Span, id: SourceId, text: &str, fragment: &str) -> bool {
    span.source_id() == id
        && text.matches(fragment).count() == 1
        && text.get(span.start()..span.end()) == Some(fragment)
}

fn source<'a>(
    row: &'a FunctionReceipt,
    unit: SourceUnitId,
    id: SourceId,
    text: &str,
    fragment: &str,
) -> Option<&'a SourceEvidence> {
    let evidence = row.source.as_ref()?;
    (!row.synthetic_origin
        && exact(row.origin, id, text, fragment)
        && evidence.role == ProjectSourceRole::Ordinary
        && evidence.source_unit == unit
        && evidence.source_item.source_unit() == unit
        && evidence.owner_root == evidence.source_item
        && evidence.owner_span == row.origin
        && evidence.lowering_span == row.origin
        && evidence.lambda.is_none()
        && matches!(evidence.callable, UnitCallableTarget::Declaration(_)))
    .then_some(evidence)
}

fn linked(
    target: &FunctionReceipt,
    caller: &FunctionReceipt,
    id: SourceId,
    text: &str,
    call: &str,
) -> bool {
    target.id != caller.id
        && matches!(target.incoming.as_slice(),[edge]
        if edge.caller==caller.id && edge.role==IncomingRole::DirectCall && exact(edge.origin,id,text,call))
}

fn observe(kind: Kind, name: &'static str) {
    let original = kind.original();
    let function = match kind {
        Kind::Node => original.split_once('\n').unwrap().1,
        Kind::String => original.as_str(),
    };
    let raw = kind.project();
    let (receipt, actual) = observe_actual_case(
        Case {
            name,
            original: raw.as_bytes(),
            expected: kind.stdout(),
        },
        "entry-owner-neighbor",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(&text[12..], raw);
    assert_eq!(&text[12..12 + original.len()], original);
    let unit = receipt.entry_source_unit;
    let id = receipt.entry_source;
    let find = |fragment| {
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| source(row, unit, id, text, fragment).is_some())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real source-qualified emission: {fragment}")
        };
        row
    };
    let main = find(kind.driver());
    let target = find(function);
    let main_source = source(main, unit, id, text, kind.driver()).unwrap();
    let target_source = source(target, unit, id, text, function).unwrap();
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main_source.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_ne!(main_source.callable, target_source.callable);
    assert_ne!(main_source.source_token, target_source.source_token);
    assert!(linked(target, main, id, text, kind.call()));
    assert!(
        actual
            .by_id
            .values()
            .all(|route| matches!(route, Route::Refine | Route::Compatibility)),
        "unclassified or legacy actual row: {:?}",
        actual.counts
    );
    assert_eq!(
        target.route,
        ProjectRoute::Refine,
        "actual original migrated target must refine: {:?}",
        actual.counts
    );
    assert_eq!(actual.by_id[&physical(target)], Route::Refine);
    let actual_main = match main.route {
        ProjectRoute::Refine => Route::Refine,
        ProjectRoute::Compatibility => Route::Compatibility,
        _ => panic!("caller must keep a classified actual route"),
    };
    assert_eq!(actual.by_id[&physical(main)], actual_main);
    if matches!(kind, Kind::Node) {
        assert_eq!(
            actual_main,
            Route::Refine,
            "original Node main now migrated"
        );
    }
    // These are oracle-only negative controls, not another compiler invocation.
    assert!(source(main, unit, id, text, function).is_none());
    let mut wrong_origin = (*target).clone();
    wrong_origin.origin = main.origin;
    assert!(source(&wrong_origin, unit, id, text, function).is_none());
    let mut wrong_target = (*target).clone();
    wrong_target.incoming[0].caller = target.id;
    assert!(!linked(&wrong_target, main, id, text, kind.call()));
    println!(
        "entry-owner-neighbor-authenticated {name} main={:?} target={:?} actual={:?}",
        physical(main),
        physical(target),
        actual.counts
    );
}

#[test]
#[ignore = "D10-R04 derived Project caller of the original two-entry cleanup"]
fn original_two_entry_owner_return_observes_actual_refine() {
    observe(Kind::Node, "two-entry-owner-return");
}

#[test]
#[ignore = "D10-R04 derived Project caller of the original unrelated String concat"]
fn original_unrelated_owned_string_concat_observes_actual_refine() {
    observe(Kind::String, "unrelated-owned-string-concat");
}
