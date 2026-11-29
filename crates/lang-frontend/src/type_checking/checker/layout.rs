use std::collections::BTreeMap;

use crate::diagnostic::{Diagnostic, Severity};

use super::*;

struct LayoutFrame<'a> {
    parent: Option<&'a LayoutFrame<'a>>,
    nominal: NominalId,
    bindings: BTreeMap<SymbolId, TypeId>,
}

impl<'a> LayoutFrame<'a> {
    fn contains(mut frame: Option<&'a Self>, nominal: NominalId) -> bool {
        while let Some(node) = frame {
            if node.nominal == nominal {
                return true;
            }
            frame = node.parent;
        }
        false
    }

    fn lookup(mut frame: Option<&'a Self>, symbol: SymbolId) -> Option<(TypeId, Option<&'a Self>)> {
        while let Some(node) = frame {
            if let Some(&actual) = node.bindings.get(&symbol) {
                return Some((actual, node.parent));
            }
            frame = node.parent;
        }
        None
    }
}

struct InlineTarget<'a> {
    nominal: NominalId,
    parent: Option<&'a LayoutFrame<'a>>,
    bindings: BTreeMap<SymbolId, TypeId>,
}

#[derive(Clone, Copy)]
struct InlineEdge {
    from: NominalId,
    to: NominalId,
    span: Span,
}

enum LayoutWalk {
    Finite,
    ReachesInvalid,
    Cycle {
        edges: Vec<InlineEdge>,
        affected: Vec<NominalId>,
    },
}

impl Checker<'_> {
    pub(super) fn check_inline_layouts(&mut self) -> Result<(), TypeCheckingError> {
        let roots = self
            .nominals
            .iter()
            .filter(|descriptor| {
                matches!(
                    descriptor.kind(),
                    NominalKind::ValueClass | NominalKind::EnumClass
                )
            })
            .map(NominalDescriptor::id)
            .collect::<Vec<_>>();
        for root in roots {
            if self.invalid_inline_nominals.contains(&root) {
                continue;
            }
            let frame = LayoutFrame {
                parent: None,
                nominal: root,
                bindings: BTreeMap::new(),
            };
            match self.walk_inline_layout(&frame, &mut Vec::new(), &mut Vec::new())? {
                LayoutWalk::Finite => {}
                LayoutWalk::ReachesInvalid => {
                    self.invalid_inline_nominals.insert(root);
                }
                LayoutWalk::Cycle { edges, affected } => {
                    self.invalid_inline_nominals.extend(affected);
                    self.emit_inline_cycle(&edges)?;
                }
            }
        }
        Ok(())
    }

    fn walk_inline_layout(
        &self,
        frame: &LayoutFrame<'_>,
        path: &mut Vec<NominalId>,
        edges: &mut Vec<InlineEdge>,
    ) -> Result<LayoutWalk, TypeCheckingError> {
        path.push(frame.nominal);
        for (component, span) in self.inline_components(frame.nominal)? {
            let Some(target) = self.inline_target(component, Some(frame)) else {
                continue;
            };
            let edge = InlineEdge {
                from: frame.nominal,
                to: target.nominal,
                span,
            };
            if LayoutFrame::contains(target.parent, target.nominal) {
                let position = path
                    .iter()
                    .rposition(|candidate| *candidate == target.nominal)
                    .unwrap_or(0);
                let mut cycle_edges = edges[position..].to_vec();
                cycle_edges.push(edge);
                let affected = path.clone();
                path.pop();
                return Ok(LayoutWalk::Cycle {
                    edges: cycle_edges,
                    affected,
                });
            }
            if self.invalid_inline_nominals.contains(&target.nominal) {
                path.pop();
                return Ok(LayoutWalk::ReachesInvalid);
            }
            edges.push(edge);
            let next = LayoutFrame {
                parent: target.parent,
                nominal: target.nominal,
                bindings: target.bindings,
            };
            let result = self.walk_inline_layout(&next, path, edges)?;
            edges.pop();
            if !matches!(result, LayoutWalk::Finite) {
                path.pop();
                return Ok(result);
            }
        }
        path.pop();
        Ok(LayoutWalk::Finite)
    }

    fn inline_components(
        &self,
        nominal: NominalId,
    ) -> Result<Vec<(TypeId, Span)>, TypeCheckingError> {
        let descriptor = self
            .nominals
            .iter()
            .find(|descriptor| descriptor.id() == nominal)
            .ok_or(TypeCheckingError::InvalidExternalBinding)?;
        let symbols = if descriptor.kind() == NominalKind::ValueClass {
            descriptor.fields().to_vec()
        } else {
            self.enum_cases
                .iter()
                .filter(|case| case.root() == nominal)
                .flat_map(|case| case.payloads().iter().map(|(symbol, _)| *symbol))
                .collect()
        };
        symbols
            .into_iter()
            .map(|symbol| {
                let ty = self
                    .symbol_type(symbol)
                    .ok_or(TypeCheckingError::InvalidExternalBinding)?;
                let span = self.component_type_spans[symbol.index()]
                    .ok_or(TypeCheckingError::InvalidExternalBinding)?;
                Ok((ty, span))
            })
            .collect()
    }

    fn inline_target<'a>(
        &self,
        mut ty: TypeId,
        mut frame: Option<&'a LayoutFrame<'a>>,
    ) -> Option<InlineTarget<'a>> {
        loop {
            match self.kind(ty) {
                TypeKind::TypeParameter(symbol) => {
                    let (actual, parent) = LayoutFrame::lookup(frame, *symbol)?;
                    ty = actual;
                    frame = parent;
                }
                TypeKind::Nullable(inner) => ty = *inner,
                TypeKind::Nominal { nominal, arguments } => {
                    let descriptor = self
                        .nominals
                        .iter()
                        .find(|descriptor| descriptor.id() == *nominal)?;
                    if !matches!(
                        descriptor.kind(),
                        NominalKind::ValueClass | NominalKind::EnumClass
                    ) {
                        return None;
                    }
                    return Some(InlineTarget {
                        nominal: *nominal,
                        parent: frame,
                        bindings: descriptor
                            .type_parameters()
                            .iter()
                            .copied()
                            .zip(arguments.iter().copied())
                            .collect(),
                    });
                }
                TypeKind::Builtin(_)
                | TypeKind::Function { .. }
                | TypeKind::Intrinsic { .. }
                | TypeKind::EnumCase { .. }
                | TypeKind::StaticSelf(_)
                | TypeKind::Capability(_)
                | TypeKind::IntegerLiteral(_)
                | TypeKind::Error
                | TypeKind::Deferred(_) => return None,
            }
        }
    }

    fn emit_inline_cycle(&mut self, edges: &[InlineEdge]) -> Result<(), TypeCheckingError> {
        let Some((closing, preceding)) = edges.split_last() else {
            return Err(TypeCheckingError::InvalidExternalBinding);
        };
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.infinite_inline_layout_code,
            "inline value layout forms an infinite recursive cycle",
            closing.span,
        )?;
        for edge in preceding {
            diagnostic.add_label(
                self.sources,
                edge.span,
                format!(
                    "inline edge nominal#{} -> nominal#{}",
                    edge.from.symbol().index(),
                    edge.to.symbol().index()
                ),
            )?;
        }
        self.diagnostics.push(diagnostic);
        Ok(())
    }
}
