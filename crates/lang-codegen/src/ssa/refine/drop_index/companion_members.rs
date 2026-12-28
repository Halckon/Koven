//! Exact companion membership, indexed once for the immutable Unit being lowered.
//! Duplicate target identities remain ambiguous; no per-call nominal scan.
use super::{HashMap, RefineDropIndex};
use lang_frontend::{
    name_resolution::{DeclarationId, UnitSymbolId},
    type_checking::{CompilationUnitTypes, UnitCallableSignature, UnitCallableTarget},
};

pub(super) type Rows = HashMap<UnitSymbolId, Option<(DeclarationId, usize)>>;

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn companion_member<'a>(
        &self,
        typed: &'a CompilationUnitTypes,
        owner: DeclarationId,
        symbol: UnitSymbolId,
    ) -> Option<&'a UnitCallableSignature> {
        let rows = self.companion_members.get_or_init(|| {
            let mut rows = Rows::new();
            for declaration in typed.signatures().declarations() {
                let Some(nominal) = declaration.nominal() else {
                    continue;
                };
                for (ordinal, member) in nominal.companion_members().iter().enumerate() {
                    let UnitCallableTarget::Symbol(symbol) = member.target() else {
                        continue;
                    };
                    rows.entry(symbol)
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some((nominal.declaration(), ordinal)));
                }
            }
            rows
        });
        let (actual_owner, ordinal) = (*rows.get(&symbol)?)?;
        if actual_owner != owner {
            return None;
        }
        let nominal = typed.signatures().declaration(owner)?.nominal()?;
        let member = nominal.companion_members().get(ordinal)?;
        (nominal.declaration() == owner && member.target() == UnitCallableTarget::Symbol(symbol))
            .then_some(member)
    }
}

#[test]
fn companion_members_index_reuses_exact_owner_and_rejects_other_qualifier() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;

    let text = r#"class P(val x: Int)
class Q { companion {
    fun first(): P = P(0)
    fun second(): P = P(1)
    fun third(): P = P(2)
} }
class R { companion { fun first(): P = P(3) } }
fun main(): Unit { val p = Q.second(); if (p.x == 1) { println("ok") } }
"#;
    let unit = UnitSource::analyze("companion-members.ko", text).unwrap();
    unit.assert_frontend_clean();
    let typed = unit.types();
    let p = unit.declaration("P", SymbolKind::Classifier);
    let q = unit.declaration("Q", SymbolKind::Classifier);
    let r = unit.declaration("R", SymbolKind::Classifier);
    let members = |owner| {
        typed
            .signatures()
            .declaration(owner)
            .unwrap()
            .nominal()
            .unwrap()
            .companion_members()
    };
    assert_eq!(members(q).len(), 3);
    assert_eq!(members(r).len(), 1);
    let index = RefineDropIndex::default();
    for owner in [q, r] {
        for member in members(owner) {
            let UnitCallableTarget::Symbol(symbol) = member.target() else {
                panic!("actual authored companion member");
            };
            assert!(std::ptr::eq(
                index.companion_member(typed, owner, symbol).unwrap(),
                member
            ));
            assert!(index.companion_member(typed, p, symbol).is_none());
            let wrong = if owner == q { r } else { q };
            assert!(index.companion_member(typed, wrong, symbol).is_none());
            assert_eq!(
                index
                    .companion_members
                    .get()
                    .unwrap()
                    .values()
                    .filter(|row| row.is_some_and(|(owner, _)| owner == q || owner == r))
                    .count(),
                4
            );
        }
    }
    let rows = index.companion_members.get().unwrap();
    for _ in 0..8 {
        for member in members(q) {
            let UnitCallableTarget::Symbol(symbol) = member.target() else {
                unreachable!()
            };
            assert!(std::ptr::eq(
                index.companion_member(typed, q, symbol).unwrap(),
                member
            ));
        }
        assert!(std::ptr::eq(index.companion_members.get().unwrap(), rows));
    }
}
