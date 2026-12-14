//! One Unit index for original receiver-borrow binding transport and retirement.
use super::{HashMap, HashSet, RefineDropIndex, UnitDropPoint, UnitSymbolId};
use lang_frontend::ownership_checking::{UnitBorrowBindingTransportFact, UnitLoweringFacts};

#[derive(Default)]
pub(super) struct Rows {
    transports: HashMap<UnitSymbolId, Option<usize>>,
    ends: HashSet<(UnitSymbolId, UnitDropPoint)>,
}

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn original_member_transport<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        binding: UnitSymbolId,
    ) -> Option<&'a UnitBorrowBindingTransportFact> {
        let transports = owned.borrow_binding_transports();
        if transports.is_empty() {
            return None;
        }
        let rows = self.member_bindings.get_or_init(|| {
            #[cfg(test)]
            work::observe(|count| count.0 += 1);
            let mut rows = Rows::default();
            for (index, fact) in transports.iter().enumerate() {
                #[cfg(test)]
                work::observe(|count| count.1 += 1);
                rows.transports
                    .entry(fact.binding())
                    .and_modify(|row| *row = None)
                    .or_insert(Some(index));
            }
            for end in owned.borrow_results().ends() {
                #[cfg(test)]
                work::observe(|count| count.1 += 1);
                rows.ends.insert((end.binding(), end.point()));
            }
            rows
        });
        #[cfg(test)]
        work::observe(|count| count.2 += 1);
        let transport = transports.get((*rows.transports.get(&binding)?)?)?;
        rows.ends
            .contains(&(binding, transport.point()))
            .then_some(transport)
    }
}

#[cfg(test)]
mod work {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::refine::observe_routing,
    };
    use lang_frontend::name_resolution::SymbolKind;
    use std::{cell::Cell, fmt::Write};

    thread_local! {
        static WORK: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
    }

    pub(super) fn observe(change: impl FnOnce(&mut (usize, usize, usize))) {
        WORK.with(|work| {
            if let Some(mut value) = work.get() {
                change(&mut value);
                work.set(Some(value));
            }
        });
    }

    #[test]
    fn member_borrow_producer_binding_work_is_linear() {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                WORK.with(|work| work.set(None));
            }
        }
        let mut measured = Vec::new();
        for size in [8, 16] {
            let mut text = String::from(
                r#"
class Holder(val item: String) { borrow fun get(): borrow String from this = this.item }
fun consume(own item: Holder): Unit {}
"#,
            );
            for i in 0..size {
                writeln!(text, r#"fun f{i}(): Unit {{ val h = Holder("kept"); block {{ borrow val value = h.get(); println(value) }}; consume(h) }} "#).unwrap();
            }
            text += "fun entry(): Unit {
";
            for i in 0..size {
                writeln!(text, "f{i}()").unwrap();
            }
            text += "}";
            let unit = UnitSource::analyze("member-binding-work.ko", &text).unwrap();
            unit.assert_frontend_clean();
            WORK.with(|work| assert!(work.replace(Some((0, 0, 0))).is_none()));
            let _reset = Reset;
            let (result, _) = observe_routing(|| {
                unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
            });
            let (program, _) = result.unwrap();
            crate::ssa::verify::verify_program(&program).unwrap();
            let (builds, rows, probes) = WORK.with(|work| work.take().unwrap());
            assert_eq!(builds, 1);
            assert_eq!(rows, 2 * size);
            assert!(probes >= 2 * size);
            measured.push(probes);
        }
        assert_eq!(measured[0] * 2, measured[1]);
    }
}
