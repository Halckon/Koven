//! Exact source evidence for the bounded `withValue` direct action's Shared inline field.
//! Independently compare the ordinary normal End with the private actual token observer.
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        LoanKind, UnitCallableOrigin, UnitLoanTarget, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{Expression, Item, NameMarker, VariableKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, NominalKind, ParameterMode,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallReceiverOrigin,
        UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeMap;

// Reject duplicate rows rather than looking up an arbitrary first match. One
// per-unit pass over each published table; no per-callback full-table query.
fn unique<'a, K: Ord, V>(rows: &'a [V], key: impl Fn(&V) -> K) -> BTreeMap<K, Option<&'a V>> {
    let mut indexed = BTreeMap::new();
    for row in rows {
        indexed
            .entry(key(row))
            .and_modify(|old| *old = None)
            .or_insert(Some(row));
    }
    indexed
}

#[derive(Debug, PartialEq, Eq)]
struct Observed {
    query: UnitExpressionId,
    action: UnitExpressionId,
    formal: UnitSymbolId,
    call: UnitExpressionId,
    operand: UnitExpressionId,
    field: UnitSymbolId,
}

fn observe(unit: &UnitSource) -> Vec<Observed> {
    let typed = unit.types();
    let owned = unit.ownership();
    let parsed = unit.parsed();
    let names = unit.names().names();
    let [source] = names.index().source_units() else {
        return Vec::new();
    };
    let source_id = source.source_id();
    let source_unit = source.id();
    assert_eq!(source_id, parsed.source_id());
    let qualify = |expression| UnitExpressionId::new(source_unit, expression);
    let node = |id: UnitExpressionId| {
        (id.source_unit() == source_unit)
            .then(|| parsed.ast().expressions().get(id.expression()).ok())
            .flatten()
    };
    let actions = unique(typed.map_with_values(), |row| row.action());
    let loans = unique(owned.loans(), |row| (row.call(), row.argument()));
    let ends = unique(owned.direct_call_loan_ends(), |row| {
        (row.loan().call(), row.loan().argument())
    });
    let receivers = unique(owned.receiver_facts(), |row| row.call());
    let projections = unique(typed.aggregate_projections(), |row| row.expression());
    let symbols = unique(
        names.source_units()[source_unit.index()]
            .resolution()
            .symbols(),
        |row| (row.span().start(), row.span().end()),
    );
    let declarations = unique(names.index().declarations(), |row| row.id());
    let bindings = unique(owned.bindings(), |row| row.symbol());
    let origins = unique(owned.callable_origins(), |row| row.expression());
    let closures = unique(owned.closures(), |row| row.expression());
    let mut captures = BTreeMap::<_, Vec<_>>::new();
    for capture in owned.captures() {
        captures.entry(capture.lambda()).or_default().push(capture);
    }
    let string = typed.types().builtin(BuiltinType::String).unwrap();
    let unit_type = typed.types().builtin(BuiltinType::Unit).unwrap();
    let mut candidates = BTreeMap::new();
    // Index action by the span of its directly authored lambda; printer calls
    // are joined to this interval in one traversal. Nested/overlapping action
    // intervals deliberately have no candidate in this finite observation.
    let mut action_intervals = BTreeMap::new();
    for (&action, row) in &actions {
        let Some(row) = row else { continue };
        let Some(action_node) = node(action) else {
            continue;
        };
        if !matches!(action_node.payload(), Expression::Lambda { .. }) {
            continue;
        }
        if row.expression().source_unit() != source_unit
            || row.receiver().source_unit() != source_unit
            || row.key().source_unit() != source_unit
        {
            continue;
        }
        let span = action_node.span();
        if span.source_id() != source_id {
            continue;
        }
        action_intervals.insert(span.start(), (span.end(), action));
    }
    let ordered: Vec<_> = action_intervals
        .iter()
        .map(|(&start, &(end, action))| (start, end, action))
        .collect();
    if ordered.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Vec::new();
    }
    for call in typed.calls() {
        if call.expression().source_unit() != source_unit
            || !call.prints_line()
            || call.aborts()
            || call.receiver().is_some()
            || !matches!(call.target(), UnitCallTarget::External(_))
            || call.return_type() != unit_type
            || call.result_source() != CallableResultSource::Owned
        {
            continue;
        }
        let Some(call_node) = node(call.expression()) else {
            continue;
        };
        let Some((_, &(end, action))) = action_intervals
            .range(..=call_node.span().start())
            .next_back()
        else {
            continue;
        };
        if call_node.span().end() > end {
            continue;
        }
        let [mode] = call.arguments() else { continue };
        if mode.argument_index() != 0
            || mode.parameter_index() != 0
            || mode.mode() != ParameterMode::Borrow
            || mode.parameter_type() != string
        {
            continue;
        }
        let Expression::Call { arguments, .. } = call_node.payload() else {
            continue;
        };
        let [argument] = arguments.as_slice() else {
            continue;
        };
        let operand = qualify(argument.value);
        let Some(Some(projection)) = projections.get(&operand) else {
            continue;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field || projection.ty() != string {
            continue;
        }
        candidates
            .entry(action)
            .and_modify(|prior| *prior = None)
            .or_insert(Some((call.expression(), operand)));
    }
    let mut observed = Vec::new();
    for (action, candidate) in candidates {
        let Some((call, operand)) = candidate else {
            continue;
        };
        let Some(Some(map)) = actions.get(&action) else {
            continue;
        };
        let Some(action_node) = node(action) else {
            continue;
        };
        let Expression::Lambda {
            parameters,
            arrow_span: Some(_),
            ..
        } = action_node.payload()
        else {
            continue;
        };
        let [parameter_span] = parameters.as_slice() else {
            continue;
        };
        let Some(Some(symbol)) = symbols.get(&(parameter_span.start(), parameter_span.end()))
        else {
            continue;
        };
        if symbol.kind() != SymbolKind::LambdaParameter {
            continue;
        }
        let formal = UnitSymbolId::new(source_unit, symbol.id());
        let Some(UnitTypeKind::Function {
            parameters,
            return_type,
            move_only: false,
        }) = typed.types().get(map.action_type())
        else {
            continue;
        };
        let [parameter] = parameters.as_slice() else {
            continue;
        };
        if parameter.mode() != ParameterMode::Borrow
            || parameter.ty() != map.value_type()
            || *return_type != unit_type
            || typed.expression_type(action) != Some(map.action_type())
            || typed.symbol_type(formal) != Some(map.value_type())
            || origins
                .get(&action)
                .and_then(|origin| *origin)
                .map(|origin| origin.origin())
                != Some(UnitCallableOrigin::Lambda(action))
            || !owned.lambda_was_entered(action)
            || closures.get(&action).and_then(|closure| *closure).is_none()
            || captures.get(&action).is_some_and(|rows| {
                rows.len() != 1
                    || rows.iter().any(|capture| {
                        let lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(
                            symbol,
                        ) = capture.source()
                        else {
                            return true;
                        };
                        symbol == formal
                            || symbol.source_unit() != source_unit
                            || capture.ty() != string
                            || capture.borrow_kind() != Some(LoanKind::Shared)
                            || bindings.get(&symbol).and_then(|binding| *binding).is_none()
                    })
            })
        {
            continue;
        }
        let Some(Some(binding)) = bindings.get(&formal) else {
            continue;
        };
        if binding.kind() != lang_frontend::ownership_checking::OwnershipBindingKind::Shared
            || binding.declaration_span() != *parameter_span
        {
            continue;
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(map.value_type())
        else {
            continue;
        };
        if !arguments.is_empty() || typed.copyability(map.value_type()) != Copyability::MoveOnly {
            continue;
        }
        let Some(nominal) = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
        else {
            continue;
        };
        if nominal.kind() != NominalKind::ValueClass || !nominal.type_parameters().is_empty() {
            continue;
        }
        let Some(Some(projection)) = projections.get(&operand) else {
            continue;
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            continue;
        };
        let Some(receiver_node) = node(receiver) else {
            continue;
        };
        if !matches!(receiver_node.payload(), Expression::Name)
            || typed.expression_type(receiver) != Some(map.value_type())
        {
            continue;
        }
        let [reference] = names.references_at(source_unit, receiver_node.span()) else {
            continue;
        };
        if reference.target() != &UnitReferenceTarget::Symbol(formal) {
            continue;
        }
        let Some(field) = nominal
            .fields()
            .iter()
            .find(|field| field.symbol() == projection.field() && field.ty() == string)
        else {
            continue;
        };
        let Some(Some(classifier)) = declarations.get(declaration) else {
            continue;
        };
        if classifier.source_unit() != source_unit || field.span().source_id() != source_id {
            continue;
        }
        let Ok(classifier_node) = parsed.ast().items().get(classifier.root()) else {
            continue;
        };
        let Item::Classifier(classifier) = classifier_node.payload() else {
            continue;
        };
        if !classifier
            .primary_constructor
            .as_ref()
            .is_some_and(|primary| {
                primary.fields.iter().any(|candidate| {
                    candidate.kind == VariableKind::Val
                        && candidate.name == NameMarker::Present(field.span())
                })
            })
        {
            continue;
        }
        let Some(Some(loan)) = loans.get(&(call, operand)) else {
            continue;
        };
        if loan.kind() != LoanKind::Shared
            || loan.begin_span().source_id() != source_id
            || loan.begin_span() != node(operand).expect("actual operand").span()
            || loan.end_span() != node(call).expect("actual call").span()
            || !owned.call_argument_completed(operand)
            || !owned.call_site_was_entered(call)
            || owned.call_may_dispatch(call) != Some(true)
            || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == formal && place.as_field_path() == Some(&[field.symbol()]))
        {
            continue;
        }
        let Some(Some(map_loan)) = loans.get(&(map.expression(), map.receiver())) else {
            continue;
        };
        let Some(map_node) = node(map.receiver()) else {
            continue;
        };
        let [map_reference] = names.references_at(source_unit, map_node.span()) else {
            continue;
        };
        let UnitReferenceTarget::Symbol(map_root) = map_reference.target() else {
            continue;
        };
        let Some(Some(map_receiver)) = receivers.get(&map.expression()) else {
            continue;
        };
        if !matches!(map_node.payload(), Expression::Name)
            || map_loan.kind() != LoanKind::Shared
            || map_loan.begin_span() != map_node.span()
            || map_receiver.source() != UnitCallReceiverOrigin::Expression(map.receiver())
            || map_receiver.kind() != UnitReceiverOwnershipKind::SharedLoan
            || map_receiver.is_receiver_reservation()
            || map_receiver.begin_span() != map_loan.begin_span()
            || map_receiver.end_span() != map_loan.end_span()
            || !matches!((map_loan.target(), map_receiver.target()), (UnitLoanTarget::Place(place), UnitReceiverOwnershipTarget::Place(receiver)) if place == receiver && place.is_root() && place.root() == *map_root)
        {
            continue;
        }
        let Some(Some(end)) = ends.get(&(call, operand)) else {
            continue;
        };
        assert_eq!(end.loan(), *loan);
        assert_eq!(
            end.point(),
            lang_frontend::ownership_checking::UnitDropPoint::CallReturn(call)
        );
        assert_eq!(end.preceding_drops(), 0);
        assert_eq!(end.preceding_call_loan_ends(), 0);
        observed.push(Observed {
            query: map.expression(),
            action,
            formal,
            call,
            operand,
            field: field.symbol(),
        });
    }
    observed
}

#[cfg(feature = "loan-observation-test-support")]
fn private_retirement(unit: &UnitSource, source: &Observed) {
    use lang_frontend::{
        ownership_checking::{Mbc02Site, UnitDropPoint},
        source::SourceMap,
    };
    let parsed = unit.parsed();
    let site = Mbc02Site {
        source: parsed.source_id(),
        query: source.query,
        action: source.action,
        formal: source.formal,
        call: source.call,
        operand: source.operand,
        field: source.field,
    };
    let run = |sites: &[Mbc02Site]| unit.observe_mbc02(sites);
    let rows = run(&[site]);
    let [row] = rows.as_slice() else {
        panic!("one actual privately removed callback child: {rows:?}");
    };
    assert_eq!(row.site, site);
    assert_eq!(row.point, UnitDropPoint::CallReturn(site.call));
    let [loan] = unit
        .ownership()
        .loans()
        .iter()
        .filter(|loan| loan.call() == source.call && loan.argument() == source.operand)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one original checker token");
    };
    assert_eq!(&row.token, loan);
    assert!(run(&[]).is_empty());
    assert!(run(&[site, site]).is_empty());
    assert!(
        run(&[Mbc02Site {
            query: site.call,
            ..site
        }])
        .is_empty()
    );
    assert!(
        run(&[Mbc02Site {
            operand: site.action,
            ..site
        }])
        .is_empty()
    );
    assert!(
        run(&[Mbc02Site {
            field: site.formal,
            ..site
        }])
        .is_empty()
    );
    let mut foreign = SourceMap::new();
    let foreign_id = foreign
        .add_source("foreign.ko", "fun entry(): Unit {}")
        .unwrap();
    assert!(
        run(&[Mbc02Site {
            source: foreign_id,
            ..site
        }])
        .is_empty()
    );
}

const DIRECT: &str = r#"value class Entry(val label: String)
fun visit(borrow m: MutableMap<String, Entry>): Boolean { return m.withValue("a", { value -> println(value.label) }) }
fun entry(): Unit { var m = mutableMapOf<String, Entry>(); m.put("a".clone(), Entry("old".clone())); println("${visit(m)}") }"#;

fn no_field_return(source: &UnitSource) {
    let typed = source.types();
    for end in source.ownership().direct_call_loan_ends() {
        assert!(
            typed.aggregate_projection(end.loan().argument()).is_none(),
            "excluded shape received an ordinary inline-field End: {end:?}"
        );
    }
}

#[test]
fn mbc02_inline_field_private_source_authority_both_layouts() {
    for analyze in [UnitSource::analyze, UnitSource::analyze_rooted] {
        let source = analyze("map-inline-field.ko", DIRECT).unwrap();
        source.assert_frontend_clean();
        let observations = observe(&source);
        if observations.len() != 1 {
            eprintln!(
                "actual MBC02 candidate facts: maps={:?} bindings={:?} origins={:?} closures={:?} captures={:?} projections={:?} loans={:?} receivers={:?} ends={:?}",
                source.types().map_with_values(),
                source.ownership().bindings(),
                source.ownership().callable_origins(),
                source.ownership().closures(),
                source.ownership().captures(),
                source.types().aggregate_projections(),
                source.ownership().loans(),
                source.ownership().receiver_facts(),
                source.ownership().direct_call_loan_ends()
            );
        }
        assert_eq!(
            observations.len(),
            1,
            "one direct lambda formal's exact Shared field and ordinary End: {observations:?}"
        );
        let observation = &observations[0];
        #[cfg(feature = "loan-observation-test-support")]
        private_retirement(&source, observation);
        assert_eq!(
            observation.action.source_unit(),
            observation.formal.source_unit()
        );
        assert_ne!(observation.query, observation.call);
        assert_ne!(observation.formal, observation.field);

        let with_capture = DIRECT
            .replace(
                "borrow m: MutableMap<String, Entry>",
                "borrow m: MutableMap<String, Entry>, row: String",
            )
            .replace("println(value.label)", "println(value.label); println(row)")
            .replace("visit(m)", "visit(m, \"row\")");
        let source = analyze("map-inline-field-capture.ko", &with_capture).unwrap();
        source.assert_frontend_clean();
        let observations = observe(&source);
        assert_eq!(
            observations.len(),
            1,
            "independent Shared String capture must not replace the slot formal"
        );
        #[cfg(feature = "loan-observation-test-support")]
        private_retirement(&source, &observations[0]);

        // A valid callback reading a captured value is not the slot formal.
        let captured = DIRECT
            .replace(
                "return m.withValue",
                "val other = Entry(\"capture\"); return m.withValue",
            )
            .replace("println(value.label)", "println(other.label)");
        let source = analyze("map-captured-field.ko", &captured).unwrap();
        source.assert_frontend_clean();
        assert!(observe(&source).is_empty());
        no_field_return(&source);
        // A field of the same formal type in a separate plain lambda cannot inherit Map authority.
        let ordinary = r#"value class Entry(val label: String)
fun entry(): Unit { val f: (borrow Entry) -> Unit = { value -> println(value.label) }; val x = Entry("old"); f(x) }"#;
        let source = analyze("non-map-field.ko", ordinary).unwrap();
        source.assert_frontend_clean();
        assert!(observe(&source).is_empty());
        no_field_return(&source);

        let mutable = DIRECT.replace("Entry(val label", "Entry(var label");
        let source = analyze("map-mutable-field.ko", &mutable).unwrap();
        source.assert_frontend_clean();
        assert!(observe(&source).is_empty());
        no_field_return(&source);

        let double_capture = with_capture
            .replace(", row: String", ", row: String, other: String")
            .replace("println(row)", "println(row); println(other)")
            .replace("visit(m, \"row\")", "visit(m, \"row\", \"other\")");
        let source = analyze("map-double-capture.ko", &double_capture).unwrap();
        source.assert_frontend_clean();
        assert!(observe(&source).is_empty());
        no_field_return(&source);
    }
}

#[test]
fn mbc02_private_index_refuses_duplicate_source_rows() {
    let rows = [(1, 2), (1, 3), (2, 4)];
    let indexed = unique(&rows, |row| row.0);
    assert_eq!(indexed[&1], None);
    assert_eq!(indexed[&2], Some(&rows[2]));
}
