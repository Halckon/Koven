//! Narrow grouped imported field print: immutable rows indexed once per Unit,
//! and actual item roots indexed once per source. Neither index grants a loan.
use super::*;
use crate::{
    parser::{Expression, FunctionBody, FunctionForm, Item},
    source::SourceId,
    type_checking::{UnitAggregateProjectionDescriptor, UnitTypeId},
};

#[cfg(test)]
thread_local! {
    static INDEX_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PRIMARY_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Default)]
pub(super) struct Rows {
    projections: BTreeMap<UnitExpressionId, Option<UnitAggregateProjectionDescriptor>>,
    non_null: BTreeSet<UnitExpressionId>,
    /// Per concrete authored nominal. Repeated callbacks over the same large
    /// field set query this immutable classification instead of rescanning.
    primary_fields: std::cell::RefCell<
        std::collections::HashMap<(SourceUnitId, SourceId, DeclarationId), PrimaryFields>,
    >,
}
type PrimaryFields = BTreeMap<UnitSymbolId, Option<UnitTypeId>>;

fn primary_field_rows(
    primary: impl IntoIterator<Item = (Span, bool)>,
    typed: impl IntoIterator<Item = (UnitSymbolId, UnitTypeId, Span)>,
    source: SourceId,
    source_unit: SourceUnitId,
) -> PrimaryFields {
    let mut primary_spans = BTreeMap::new();
    for (span, immutable) in primary {
        if span.source_id() == source {
            primary_spans
                .entry(span_key(span))
                .and_modify(|prior| *prior = None)
                .or_insert(Some(immutable));
        }
    }
    let fields: Vec<_> = typed.into_iter().collect();
    let mut counts = BTreeMap::new();
    for &(_, _, span) in &fields {
        if span.source_id() == source {
            *counts.entry(span_key(span)).or_insert(0usize) += 1;
        }
    }
    let mut rows = PrimaryFields::new();
    for (symbol, ty, span) in fields {
        let candidate = (symbol.source_unit() == source_unit
            && span.source_id() == source
            && primary_spans.get(&span_key(span)) == Some(&Some(true))
            && counts.get(&span_key(span)) == Some(&1))
        .then_some(ty);
        rows.entry(symbol)
            .and_modify(|prior| *prior = None)
            .or_insert(candidate);
    }
    rows
}

impl Rows {
    fn new(typed: &CompilationUnitTypes) -> Self {
        #[cfg(test)]
        INDEX_BUILDS.with(|count| count.set(count.get() + 1));
        Self::from_rows(
            typed.aggregate_projections().iter().copied(),
            typed.non_null_uses().iter().map(|row| row.expression()),
        )
    }

    fn from_rows(
        projections: impl IntoIterator<Item = UnitAggregateProjectionDescriptor>,
        non_null: impl IntoIterator<Item = UnitExpressionId>,
    ) -> Self {
        let mut rows = Self::default();
        for row in projections {
            rows.projections
                .entry(row.expression())
                .and_modify(|prior| *prior = None)
                .or_insert(Some(row));
        }
        rows.non_null.extend(non_null);
        rows
    }

    /// Any projection row, including an ambiguous duplicate, poisons a group.
    pub(super) fn has_projection(&self, expression: UnitExpressionId) -> bool {
        self.projections.contains_key(&expression)
    }

    /// Only a unique leaf row can qualify; duplicates are never chosen first.
    pub(super) fn unique_projection(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        self.projections.get(&expression).copied().flatten()
    }

    pub(super) fn has_non_null(&self, expression: UnitExpressionId) -> bool {
        self.non_null.contains(&expression)
    }
}

impl Checker<'_> {
    pub(super) fn imported_grouped_field_rows(&self) -> &Rows {
        self.unit_imported_grouped_field_rows
            .unwrap_or(&self.imported_grouped_field_rows)
            .get_or_init(|| Rows::new(self.typed))
    }

    /// Only a unique source-local field declared as primary-constructor val
    /// on the selected typed nominal qualifies. No per-callback field scan.
    pub(super) fn mbc02_primary_val_type(
        &self,
        declaration: DeclarationId,
        field: UnitSymbolId,
    ) -> Option<UnitTypeId> {
        let source = self.parsed.source_id();
        let unit = self.source_unit;
        let row = self.names.index().declarations().get(declaration.index())?;
        if row.id() != declaration
            || row.source_unit() != unit
            || row.name_span().source_id() != source
            || field.source_unit() != unit
        {
            return None;
        }
        let mut cache = self
            .imported_grouped_field_rows()
            .primary_fields
            .borrow_mut();
        let fields = cache.entry((unit, source, declaration)).or_insert_with(|| {
            #[cfg(test)]
            PRIMARY_BUILDS.with(|count| count.set(count.get() + 1));
            let Some(nominal) = self
                .typed
                .signatures()
                .declaration(declaration)
                .and_then(|row| row.nominal())
            else {
                return PrimaryFields::new();
            };
            let Ok(node) = self.parsed.ast().items().get(row.root()) else {
                return PrimaryFields::new();
            };
            let Item::Classifier(classifier) = node.payload() else {
                return PrimaryFields::new();
            };
            let Some(primary) = &classifier.primary_constructor else {
                return PrimaryFields::new();
            };
            primary_field_rows(
                primary.fields.iter().filter_map(|field| {
                    let NameMarker::Present(span) = field.name else {
                        return None;
                    };
                    Some((span, field.kind == VariableKind::Val))
                }),
                nominal
                    .fields()
                    .iter()
                    .map(|signature| (signature.symbol(), signature.ty(), signature.span())),
                source,
                unit,
            )
        });
        fields.get(&field).copied().flatten()
    }

    /// The exact call expression must also be the entire body authored in one
    /// reachable function item. Merely being the current return value is not
    /// proof of this: an expression body may contain an explicit nested return.
    pub(super) fn has_direct_imported_grouped_field_body(&self, call: UnitExpressionId) -> bool {
        if call.source_unit() != self.source_unit {
            return false;
        }
        let ast = self.parsed.ast();
        let bodies = self
            .imported_grouped_field_bodies
            .get_or_init(|| direct_bodies(self.parsed, self.source_unit));
        let Some(item) = bodies.get(&call).copied().flatten() else {
            return false;
        };
        matches!(
            ast.items().get(item).ok().map(|node| node.payload()),
            Some(Item::Function {
                form: FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    result_source: None,
                    ..
                },
                ..
            }) if *expression == call.expression()
        ) && ast.expressions().get(call.expression()).is_ok_and(|node| {
            matches!(node.payload(), Expression::Call { .. })
                && node.span().source_id() == self.parsed.source_id()
        })
    }
}

fn direct_bodies(
    parsed: &ParsedFile,
    source: SourceUnitId,
) -> BTreeMap<UnitExpressionId, Option<ItemId>> {
    let ast = parsed.ast();
    let mut bodies = BTreeMap::new();
    let mut pending = parsed.roots().to_vec();
    let mut visited = BTreeSet::new();
    while let Some(item) = pending.pop() {
        // These raw item indices are local to this one sealed parsed file.
        if !visited.insert(item.index()) {
            continue;
        }
        let Ok(node) = ast.items().get(item) else {
            continue;
        };
        match node.payload() {
            Item::Modified { declaration, .. } => pending.push(*declaration),
            Item::Classifier(classifier) => {
                if let Some(body) = &classifier.body {
                    pending.extend(body.members.iter().copied());
                }
            }
            Item::Companion(companion) => pending.extend(companion.body.members.iter().copied()),
            Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression, .. },
                        result_source: None,
                        ..
                    },
                ..
            } if ast
                .expressions()
                .get(*expression)
                .is_ok_and(|body| matches!(body.payload(), Expression::Call { .. })) =>
            {
                bodies
                    .entry(UnitExpressionId::new(source, *expression))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(item));
            }
            _ => {}
        }
    }
    bodies
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn direct_body_and_duplicate_projection_indices_preserve_exact_source_identity() {
        let fixture = Fixture::standard_source(
            "grouped.ko",
            r#"class Part(val value: String)
fun read(p: Part): Unit = println((p.value))
fun blockRead(p: Part): Unit { println((p.value)) }
fun nestedRead(flag: Boolean, p: Part): Unit =
    if (flag) {
        println((p.value))
        return
    } else { println("other") }
"#,
            true,
        );
        let parsed = &fixture.parsed[0];
        let source = fixture.names.names().index().source_units()[0].id();
        let bodies = direct_bodies(parsed, source);
        let [direct] = bodies.keys().copied().collect::<Vec<_>>()[..] else {
            panic!("only the entire direct function body is eligible: {bodies:?}");
        };
        let call = parsed.ast().expressions().get(direct.expression()).unwrap();
        assert_eq!(fixture.sources.slice(call.span()), Ok("println((p.value))"));
        let typed = fixture.typed.types();
        let row = typed
            .aggregate_projections()
            .iter()
            .copied()
            .find(|row| {
                let node = parsed
                    .ast()
                    .expressions()
                    .get(row.expression().expression())
                    .unwrap();
                node.span().start() > call.span().start() && node.span().end() < call.span().end()
            })
            .expect("unique actual projection of the authored direct body");
        let leaf = row.expression();
        let rows = Rows::new(typed);
        assert_eq!(rows.unique_projection(leaf), Some(row));
        let poisoned = Rows::from_rows([row, row], [leaf]);
        assert!(poisoned.has_projection(leaf));
        assert!(poisoned.unique_projection(leaf).is_none());
        assert!(poisoned.has_non_null(leaf));
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let eligible = owned
            .loans()
            .iter()
            .filter(|loan| {
                loan.call() == direct && fixture.sources.slice(loan.begin_span()) == Ok("(p.value)")
            })
            .collect::<Vec<_>>();
        let [eligible] = eligible.as_slice() else {
            panic!("one actual grouped direct token");
        };
        assert_eq!(
            owned
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == eligible.call())
                .count(),
            1
        );
        for negative in owned.loans().iter().filter(|loan| {
            loan.call() != direct && fixture.sources.slice(loan.begin_span()) == Ok("(p.value)")
        }) {
            assert!(
                !owned
                    .direct_call_loan_ends()
                    .iter()
                    .any(|row| row.loan().call() == negative.call())
            );
        }
        let rejected_count = owned
            .loans()
            .iter()
            .filter(|loan| {
                loan.call() != direct && fixture.sources.slice(loan.begin_span()) == Ok("(p.value)")
            })
            .count();
        assert_eq!(
            rejected_count, 2,
            "actual block and nested explicit-return tokens must both be observed"
        );
    }
}

#[cfg(test)]
mod unit_work_tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn grouped_field_rows_are_indexed_once_across_sources_and_functions() {
        fn source(package: &str) -> String {
            let mut text = format!("package {package}\nclass Part(val value: String)\n");
            for n in 0..8 {
                text.push_str(&format!(
                    "fun read{n}(p: Part): Unit = println((p.value))\n"
                ));
            }
            text
        }
        let a = source("first");
        let b = source("second");
        let fixture = Fixture::new(&[("first/main.ko", &a), ("second/main.ko", &b)]);
        INDEX_BUILDS.with(|count| count.set(0));
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let count = INDEX_BUILDS.with(|count| count.get());
        let grouped = owned
            .loans()
            .iter()
            .filter(|loan| fixture.sources.slice(loan.begin_span()) == Ok("(p.value)"))
            .collect::<Vec<_>>();
        assert_eq!(grouped.len(), 16);
        for loan in grouped {
            assert_eq!(
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.loan().call() == loan.call())
                    .count(),
                1
            );
        }
        assert_eq!(
            count, 1,
            "16 actual grouped candidates from two sources share one Unit row index"
        );
    }
}

#[cfg(test)]
mod mbc02_field_tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn mbc02_primary_fields_refuse_duplicate_span_and_symbol_rows() {
        let fixture = Fixture::standard_source(
            "mbc02-fields.ko",
            "value class V(val first: String, var second: String)
fun entry(): Unit {}",
            true,
        );
        let declarations = fixture.names.names().index().declarations();
        let declaration = declarations.iter().find(|row| row.name() == "V").unwrap();
        let nominal = fixture
            .typed
            .types()
            .signatures()
            .declaration(declaration.id())
            .unwrap()
            .nominal()
            .unwrap();
        let [first, second] = nominal.fields() else {
            panic!("two actual fields");
        };
        let source = first.span().source_id();
        let unit = declaration.source_unit();
        let a = (first.symbol(), first.ty(), first.span());
        let b = (second.symbol(), second.ty(), second.span());
        let primary = [(first.span(), true), (second.span(), false)];
        let rows = primary_field_rows(primary, [a, b], source, unit);
        assert_eq!(rows[&a.0], Some(a.1));
        assert_eq!(rows[&b.0], None);
        assert_eq!(
            primary_field_rows([primary[0], primary[0], primary[1]], [a, b], source, unit)[&a.0],
            None
        );
        assert_eq!(
            primary_field_rows(primary, [a, a, b], source, unit)[&a.0],
            None
        );
        assert_eq!(
            primary_field_rows(primary, [a, (b.0, b.1, a.2)], source, unit)[&a.0],
            None
        );
    }

    #[test]
    fn mbc02_foreign_primary_field_does_not_publish_ordinary_end() {
        let fixture = Fixture::new(&[
            ("provider/entry.ko", "package provider
value class Entry(val label: String)"),
            ("consumer/main.ko", "package consumer
import provider.*
fun visit(borrow m: MutableMap<String, Entry>): Boolean { return m.withValue(\"a\", { value -> println(value.label) }) }"),
        ]);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [loan] = owned
            .loans()
            .iter()
            .filter(|loan| fixture.sources.slice(loan.begin_span()) == Ok("value.label"))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual foreign field token");
        };
        assert!(
            !owned
                .direct_call_loan_ends()
                .iter()
                .any(|end| end.loan() == loan)
        );
    }

    #[test]
    fn mbc02_repeated_callbacks_share_one_nominal_primary_index() {
        let mut text = String::from(
            "value class Entry(val label: String)
",
        );
        for i in 0..12 {
            text.push_str(&format!("fun visit{i}(borrow m: MutableMap<String, Entry>): Boolean {{ return m.withValue(\"a\", {{ value -> println(value.label) }}) }}
"));
        }
        let fixture = Fixture::standard_source("mbc02-repeat.ko", &text, true);
        PRIMARY_BUILDS.with(|count| count.set(0));
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let fields = owned
            .loans()
            .iter()
            .filter(|loan| fixture.sources.slice(loan.begin_span()) == Ok("value.label"))
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), 12);
        for loan in fields {
            assert_eq!(
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|end| end.loan() == loan)
                    .count(),
                1
            );
        }
        assert_eq!(PRIMARY_BUILDS.with(|count| count.get()), 1);
    }
}
