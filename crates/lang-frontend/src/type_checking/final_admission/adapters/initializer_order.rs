use super::super::FinalTypeAdmissionInternalError;
use super::{Facts, Namespace, ParsedFile, TypeCheckingError, Unit, UnitSymbolId};
use crate::{
    ast::ItemId,
    parser::{Item, NameMarker},
};

/// 仅声明 initializer 之间的真实名称引用建立依赖；不推导或改变任何 raw 类型。
/// 先核定义根因，再核其读取点，避免 source-key 顺序成为诊断因果顺序。
pub(in super::super) fn initializer_order(
    files: &[(&ParsedFile, Unit<'_>)],
) -> Result<Vec<(usize, ItemId)>, FinalTypeAdmissionInternalError> {
    use FinalTypeAdmissionInternalError as Internal;
    use std::collections::{BTreeMap, BTreeSet};
    let mut definitions = BTreeMap::new();
    for (file_index, (parsed, facts)) in files.iter().enumerate() {
        let mut pending = parsed.roots().iter().rev().copied().collect::<Vec<_>>();
        while let Some(item) = pending.pop() {
            let node = parsed
                .ast()
                .items()
                .get(item)
                .map_err(TypeCheckingError::from)?;
            match node.payload() {
                Item::Modified { declaration, .. } => pending.push(*declaration),
                Item::Classifier(classifier) => {
                    if let Some(body) = &classifier.body {
                        pending.extend(body.members.iter().rev().copied());
                    }
                }
                Item::Companion(companion) => {
                    pending.extend(companion.body.members.iter().rev().copied())
                }
                Item::Variable {
                    name: NameMarker::Present(span),
                    initializer,
                    ..
                }
                | Item::Constant {
                    name: NameMarker::Present(span),
                    initializer,
                    ..
                } => {
                    let (symbol, _) =
                        facts
                            .declaration(*span)
                            .ok_or(Internal::MissingRequiredFact {
                                span: *span,
                                kind: "initializer declaration identity",
                            })?;
                    let initializer_span = parsed
                        .ast()
                        .expressions()
                        .get(*initializer)
                        .map_err(TypeCheckingError::from)?
                        .span();
                    definitions.insert(symbol, (file_index, item, initializer_span));
                }
                // 函数/析构的局部声明仍在其实际 body 上下文中按原 AST 遍历。
                _ => {}
            }
        }
    }
    let mut dependencies = BTreeMap::<UnitSymbolId, BTreeSet<UnitSymbolId>>::new();
    let mut dependents = BTreeMap::<UnitSymbolId, BTreeSet<UnitSymbolId>>::new();
    for (&symbol, &(file_index, _, span)) in &definitions {
        let facts = &files[file_index].1;
        let edges = facts
            .names
            .names()
            .references()
            .iter()
            .filter(|reference| {
                reference.source_unit() == facts.source
                    && reference.namespace() == Some(Namespace::Value)
                    && reference.span().start() >= span.start()
                    && reference.span().end() <= span.end()
            })
            .filter_map(|reference| facts.referenced_symbol(reference.span()))
            .filter(|target| definitions.contains_key(target))
            .collect::<BTreeSet<_>>();
        for &target in &edges {
            dependents.entry(target).or_default().insert(symbol);
        }
        dependencies.insert(symbol, edges);
    }
    let mut ready = dependencies
        .iter()
        .filter_map(|(&symbol, edges)| edges.is_empty().then_some(symbol))
        .collect::<BTreeSet<_>>();
    let mut ordered = Vec::with_capacity(definitions.len());
    while let Some(symbol) = ready.pop_first() {
        if dependencies.remove(&symbol).is_none() {
            continue;
        }
        let &(file, item, _) = &definitions[&symbol];
        ordered.push((file, item));
        for dependent in dependents.get(&symbol).into_iter().flatten() {
            if let Some(edges) = dependencies.get_mut(dependent) {
                edges.remove(&symbol);
                if edges.is_empty() {
                    ready.insert(*dependent);
                }
            }
        }
    }
    // 循环不会获得新语义或伪造的类型；仍检查每个原 initializer 的真实 Deferred。
    // 稳定次序至少保留原始未完成根因，独立错误也继续检查。
    for symbol in dependencies.keys() {
        let &(file, item, _) = &definitions[symbol];
        ordered.push((file, item));
    }
    Ok(ordered)
}
