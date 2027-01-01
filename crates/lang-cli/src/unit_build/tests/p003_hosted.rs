//! Exact P0-03 public frontend acceptance; never selects or executes poll.
use crate::{
    bootstrap::prepare_single_source,
    project_build::prepare_project_unit,
    project_command::TemporaryDirectory,
    unit_build::{
        CheckedProducts, CheckedUnit, check_project_unit_frontend, check_single_unit_frontend,
    },
};
use lang_frontend::{
    analysis::UnitNameSnapshot,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        LoanKind, UnitConditionalOwnerEdge as Edge, UnitConditionalOwnerState as Custody,
        UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{Expression, Statement},
    source::{SourceId, Span},
    type_checking::{UnitExpressionId, UnitStatementId},
};
use std::fs;

const DIRECT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/direct/reduced.ko"
));
const ALTERNATIVE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/alternative/reduced.ko"
));

fn one<T>(rows: impl Iterator<Item = T>, label: &str) -> T {
    let mut rows = rows;
    let first = rows.next().unwrap_or_else(|| panic!("missing {label}"));
    assert!(rows.next().is_none(), "duplicate {label}");
    first
}

fn inside(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}

fn inspect(
    snapshot: &UnitNameSnapshot,
    checked: &CheckedUnit<'_>,
    user: SourceId,
    raw: &str,
    direct: bool,
) {
    let sources = snapshot.sources();
    let names = snapshot.validated_names().expect("actual validated names");
    assert!(std::ptr::eq(checked.names, names));
    assert_eq!(sources.source_text(user), Ok(raw));
    let CheckedProducts::Basic { typed, owned, .. } = &checked.products else {
        panic!("public host must admit ordinary validated Basic, not a private prepared product");
    };
    let product = owned.ownership();
    assert!(product.is_compatible_with(typed));
    assert!(product.diagnostics().is_empty() && product.deferred().is_empty());
    let inputs = snapshot.inputs();
    let input = one(
        inputs.iter().filter(|row| row.source_id() == user),
        "actual user input",
    );
    let ast = input.parsed().ast();
    let index = names.names().index();
    let poll = one(
        index.declarations().iter().filter(|row| {
            row.kind() == SymbolKind::Function
                && row.name() == "poll"
                && row.name_span().source_id() == user
        }),
        "authored poll declaration",
    );
    let unit = poll.source_unit();
    let roster = &index.source_units()[unit.index()];
    assert_eq!(roster.id(), unit);
    assert_eq!(roster.source_id(), user);
    let local_names = &names.names().source_units()[unit.index()];
    assert_eq!(local_names.source_unit(), unit);
    let resolution = local_names.resolution();
    assert_eq!(resolution.source_id(), user);
    let scope = ast.items().get(poll.root()).unwrap().span();
    let local = |spelling: &str| {
        let symbol = one(
            resolution.symbols().iter().filter(|symbol| {
                symbol.kind() == SymbolKind::Variable
                    && inside(scope, symbol.span())
                    && sources.slice(symbol.span()) == Ok(spelling)
            }),
            "authored local binding",
        );
        (UnitSymbolId::new(unit, symbol.id()), symbol.span())
    };
    let (root, root_span) = local("connection");
    let (control, subject, entries) = one(
        ast.expressions()
            .iter()
            .filter_map(|(id, node)| match node.payload() {
                Expression::When {
                    subject: Some(subject),
                    entries,
                    ..
                } if inside(scope, node.span()) => Some((id, *subject, entries)),
                _ => None,
            }),
        "actual terminal when",
    );
    let [ok, err] = entries.as_slice() else {
        panic!("exact two authored terminal arms")
    };
    assert!(sources.slice(ok.span).unwrap().starts_with("is Ok ->"));
    assert!(sources.slice(err.span).unwrap().starts_with("is Err ->"));
    let [reference] = names
        .names()
        .references_at(unit, ast.expressions().get(subject).unwrap().span())
    else {
        panic!("one actual Result subject reference")
    };
    assert!(matches!(reference.target(), UnitReferenceTarget::Symbol(symbol) if *symbol == root));
    let round = one(
        ast.statements()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Statement::While { body, .. } if inside(scope, node.span()) => Some(*body),
                _ => None,
            }),
        "authored poll round",
    );
    let control = UnitExpressionId::new(unit, control);
    let point = UnitDropPoint::AfterStatement(UnitStatementId::new(unit, round));
    let conditional = product.conditional_owners();
    let user_symbols = conditional
        .symbols()
        .iter()
        .copied()
        .filter(|symbol| symbol.source_unit() == unit)
        .collect::<Vec<_>>();
    let expression = |spelling: &str| {
        one(
            ast.expressions().iter().filter_map(|(id, node)| {
                (inside(scope, node.span()) && sources.slice(node.span()) == Ok(spelling))
                    .then_some(UnitExpressionId::new(unit, id))
            }),
            "authored expression",
        )
    };
    let timeout = expression(if direct {
        "timeout(connection.error)"
    } else {
        "timeout(reason)"
    });
    let argument = expression(if direct { "connection.error" } else { "reason" });
    let loan = one(
        product
            .loans()
            .iter()
            .filter(|row| row.call() == timeout && row.kind() == LoanKind::Shared),
        "actual timeout shared loan",
    );
    assert_eq!(loan.argument(), argument);
    if direct {
        assert_eq!(user_symbols, [root]);
        assert_eq!(
            conditional.edge(Edge::Branch { control, branch: 0 }),
            &[(root, Custody::Moved)]
        );
        assert_eq!(
            conditional.edge(Edge::Branch { control, branch: 1 }),
            &[(root, Custody::Held)]
        );
        let drop = one(
            product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(root)),
            "actual conditional root cleanup",
        );
        assert_eq!(drop.value_origin(), root_span);
        assert_eq!(drop.point(), point);
        assert!(conditional.drops_at(point, root));
        let projection = typed
            .types()
            .aggregate_projection(argument)
            .expect("actual Err field projection");
        assert!(
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == root && place.as_field_path() == Some([projection.field()].as_slice()))
        );
    } else {
        assert!(user_symbols.is_empty());
        assert!(
            conditional
                .edge(Edge::Branch { control, branch: 0 })
                .is_empty()
        );
        assert!(
            conditional
                .edge(Edge::Branch { control, branch: 1 })
                .is_empty()
        );
        assert!(!conditional.drops_at(point, root));
        let (reason, marker) = local("reason");
        assert!(
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == reason && place.is_root())
        );
        let drops = product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(reason))
            .collect::<Vec<_>>();
        assert!(!drops.is_empty());
        assert!(
            drops
                .iter()
                .all(|row| row.value_origin() == marker && !row.is_conditional_temporary())
        );
    }
}

#[test]
fn p003_original_poll_public_host_admits_validated_basic_in_both_entries() {
    visit_hosts(|_, _, _, _, _, _| {});
}

fn visit_hosts(
    mut visit: impl FnMut(
        &UnitNameSnapshot,
        &CheckedUnit<'_>,
        &lang_frontend::type_checking::TypeEnvironment,
        SourceId,
        bool,
        &str,
    ),
) {
    assert_eq!((DIRECT.len(), ALTERNATIVE.len()), (638, 674));
    for (direct, raw, fingerprint) in [
        (true, DIRECT, 0x2ed3fc5a43bdaf85u64),
        (false, ALTERNATIVE, 0x13a47c797ea35995u64),
    ] {
        assert_eq!(
            raw.bytes()
                .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash
                    ^ u64::from(byte))
                .wrapping_mul(0x100_0000_01b3)),
            fingerprint
        );
        let dir = TemporaryDirectory::create().expect("actual source directory");
        let single = dir.path().join("single.ko");
        fs::write(&single, raw.as_bytes()).unwrap();
        let prepared = prepare_single_source(&single, None).expect("actual Single snapshot");
        let checked =
            check_single_unit_frontend(&prepared.snapshot, &prepared.types, prepared.source)
                .expect("actual Single public frontend admission");
        inspect(&prepared.snapshot, &checked, prepared.source, raw, direct);
        visit(
            &prepared.snapshot,
            &checked,
            &prepared.types,
            prepared.source,
            direct,
            "Single",
        );

        let root = dir.path().join("src");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("main.ko"), raw.as_bytes()).unwrap();
        let manifest = dir.path().join("project.toml");
        fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"p003-host-acceptance\"\nsource-roots = [\"src\"]\n").unwrap();
        let prepared =
            prepare_project_unit(&manifest, &[], false).expect("actual Project snapshot");
        let [user] = prepared.root_sources.as_slice() else {
            panic!("one actual Project user root")
        };
        let intake = prepared
            .resource_sources
            .as_ref()
            .expect("actual Project resource registry");
        assert_eq!(intake.users.as_slice(), [*user]);
        let checked =
            check_project_unit_frontend(&prepared.snapshot, &prepared.types, Some(intake))
                .expect("actual Project public frontend admission");
        inspect(&prepared.snapshot, &checked, *user, raw, direct);
        visit(
            &prepared.snapshot,
            &checked,
            &prepared.types,
            *user,
            direct,
            "Project",
        );
    }
}

#[cfg(feature = "project-route-observation-test-support")]
#[test]
fn p003_original_poll_public_host_compiles_without_native_entry_both_layouts() {
    use lang_codegen::project_route_observation::verify_original_poll;
    use lang_frontend::{ownership_checking::owned_compilation_unit_view, source::SourceMap};
    let mut outcomes = Vec::new();
    visit_hosts(|snapshot, checked, environment, source, direct, layout| {
        let CheckedProducts::Basic {
            final_types,
            typed,
            owned,
        } = &checked.products
        else {
            panic!("actual checked Basic products")
        };
        let inputs = snapshot.inputs();
        let view = owned_compilation_unit_view(
            snapshot.sources(),
            &inputs,
            checked.names,
            environment,
            typed,
            owned,
        )
        .expect("exact checked products");
        assert_eq!(
            verify_original_poll(&view, source),
            Err("P003 source/signature admission".to_owned())
        );
        let view = view
            .with_final_types(final_types)
            .expect("same final type receipt");
        let mut foreign = SourceMap::new();
        let foreign_id = foreign
            .add_source("same.ko", snapshot.sources().source_text(source).unwrap())
            .unwrap();
        assert_eq!(
            verify_original_poll(&view, foreign_id),
            Err("P003 source/signature admission".to_owned())
        );
        let other = inputs
            .iter()
            .find(|row| row.source_id() != source)
            .expect("actual standard source");
        assert_eq!(
            verify_original_poll(&view, other.source_id()),
            Err("P003 source/signature admission".to_owned())
        );
        let result = verify_original_poll(&view, source);
        if let Ok(receipt) = &result {
            assert_eq!(receipt.source, source);
            assert_eq!(receipt.origin.source_id(), source);
        }
        outcomes.push((direct, layout.to_owned(), result));
    });
    assert_eq!(outcomes.len(), 4);
    assert!(
        outcomes.iter().all(|(_, _, result)| result.is_ok()),
        "P003 ordinary compile-only outcomes: {outcomes:#?}"
    );
}
