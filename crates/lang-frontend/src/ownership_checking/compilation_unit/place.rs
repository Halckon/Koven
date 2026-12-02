//! Source-qualified named place identity and logical path overlap.

use crate::name_resolution::UnitSymbolId;

use super::super::{
    ElementIndexIdentity,
    place_overlap_kernel::{legacy_projection_steps, ordered_places_overlap},
};

/// compilation-unit 中由根 binding、字段路径及完整逻辑索引路径组成的稳定 place。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnitOwnershipPlace {
    root: UnitSymbolId,
    fields: Vec<UnitSymbolId>,
    elements: Vec<ElementIndexIdentity>,
}

impl UnitOwnershipPlace {
    pub(in crate::ownership_checking) fn new(
        root: UnitSymbolId,
        fields: Vec<UnitSymbolId>,
    ) -> Self {
        Self {
            root,
            fields,
            elements: Vec::new(),
        }
    }

    pub(in crate::ownership_checking) fn push_field(&mut self, field: UnitSymbolId) -> bool {
        if !super::super::place_overlap_kernel::can_push_field(self.elements.len()) {
            return false;
        }
        self.fields.push(field);
        true
    }

    pub(in crate::ownership_checking) fn push_element(&mut self, element: ElementIndexIdentity) {
        self.elements.push(element);
    }

    /// 返回拥有该 place 的 source-qualified 根 binding。
    #[must_use]
    pub const fn root(&self) -> UnitSymbolId {
        self.root
    }

    /// 返回从根到目标的字段路径。
    #[must_use]
    pub fn fields(&self) -> &[UnitSymbolId] {
        &self.fields
    }

    /// Prove that the whole path contains only fields. The root-only path is
    /// the empty slice; an indexed path is never a partial field match.
    #[must_use]
    pub fn as_field_path(&self) -> Option<&[UnitSymbolId]> {
        self.elements.is_empty().then_some(self.fields.as_slice())
    }

    /// Prove the whole path has a field-only prefix followed by a nonempty
    /// index-only suffix ending at the element. Never truncate nested indices.
    #[must_use]
    pub fn as_terminal_element_path(&self) -> Option<(&[UnitSymbolId], &[ElementIndexIdentity])> {
        (!self.elements.is_empty()).then_some((self.fields.as_slice(), self.elements.as_slice()))
    }

    /// 返回 terminal 顺序容器逻辑索引；非 element place 返回 `None`。
    #[must_use]
    pub const fn element(&self) -> Option<ElementIndexIdentity> {
        match self.elements.as_slice().last() {
            Some(element) => Some(*element),
            None => None,
        }
    }

    /// 返回字段路径之后从外到内的完整逻辑索引路径。
    #[must_use]
    pub fn elements(&self) -> &[ElementIndexIdentity] {
        &self.elements
    }

    /// 返回该 place 是否精确表示根 binding 自身。
    #[must_use]
    pub const fn is_root(&self) -> bool {
        self.fields.is_empty() && self.elements.is_empty()
    }

    pub(in crate::ownership_checking) fn overlaps(&self, other: &Self) -> bool {
        ordered_places_overlap(
            &self.root,
            legacy_projection_steps(&self.fields, &self.elements),
            &other.root,
            legacy_projection_steps(&other.fields, &other.elements),
        )
    }
}

#[test]
fn sequential_projections_compare_actual_known_and_dynamic_index_paths() {
    use crate::{
        analysis::{UnitSourceDescriptor, analyze_unit_names, analyze_unit_recovery},
        ownership_checking::UnitLoanTarget,
        source::SourceMap,
        type_checking::standard_environments,
    };
    let mut sources = SourceMap::new();
    let source = sources
        .add_source(
            "projection.ko",
            "fun run(own xs: List<List<List<Int>>>, i: Int) { for (_ in xs[0]) {}\nfor (_ in xs[0][0]) {}\nfor (_ in xs[0][1]) {}\nfor (_ in xs[i][0]) {} }",
        )
        .unwrap();
    let (environment, types) = standard_environments();
    let names = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(source)],
        environment,
    )
    .unwrap();
    assert!(names.names().diagnostics().is_empty());
    let (typed, owned) = analyze_unit_recovery(&names, &types).unwrap();
    assert!(typed.diagnostics().is_empty());
    assert!(owned.diagnostics().is_empty());
    let places = owned
        .iterations()
        .iter()
        .map(|plan| match plan.source() {
            Some(UnitLoanTarget::Place(place)) => place,
            _ => panic!("actual named provider"),
        })
        .collect::<Vec<_>>();
    let [prefix, exact, sibling, dynamic] = places.as_slice() else {
        panic!("actual projection paths");
    };
    assert!(places.iter().all(|place| place.as_field_path().is_none()));
    use ElementIndexIdentity::{Known, Unknown};
    for (place, indices) in [
        (*prefix, &[Known(0)][..]),
        (*exact, &[Known(0), Known(0)][..]),
        (*sibling, &[Known(0), Known(1)][..]),
        (*dynamic, &[Unknown, Known(0)][..]),
    ] {
        assert_eq!(place.as_terminal_element_path(), Some((&[][..], indices)));
    }
    assert!(prefix.overlaps(exact));
    assert!(!exact.overlaps(sibling));
    assert!(exact.overlaps(dynamic));
    assert!(owned.validate().is_ok());
}
