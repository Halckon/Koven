//! SPEC-1474：从同轮语法和名称解析取得声明，不从待核对的投影反推。
use super::{HashMap, UnitSymbolId};
use crate::{
    ownership_checking::kernel_projection::source::{Source, bytes},
    parser::{Item, NameMarker, Statement},
    type_checking::{Copyability, DestructuringMode, UnitStatementId},
};
use lang_frontend_kernel::input::{Input, Op, Span};

struct Site {
    declaration: Span,
    initializer: Option<Span>,
    ordinal: usize,
}

pub(super) struct Declarations(HashMap<UnitSymbolId, Site>);

impl Declarations {
    pub(super) fn new(src: &Source<'_>) -> Self {
        let mut by_name = HashMap::new();
        let mut record = |name: NameMarker, span, initializer| {
            if let NameMarker::Present(name) = name {
                by_name.insert(
                    name,
                    Site {
                        declaration: bytes(span),
                        initializer,
                        ordinal: 0,
                    },
                );
            }
        };
        for (_, item) in src.ast.items().iter() {
            if let Item::Function { parameters, .. } = item.payload() {
                for param in parameters {
                    record(param.name, param.span, None);
                }
            }
        }
        let mut sites = HashMap::new();
        for (id, stmt) in src.ast.statements().iter() {
            match stmt.payload() {
                Statement::LocalVariable { declaration } => {
                    if let Ok(Item::Variable {
                        name, initializer, ..
                    }) = src.item(*declaration)
                        && let Ok(value) = src.expression(*initializer)
                    {
                        record(*name, stmt.span(), Some(bytes(value.span())));
                    }
                }
                Statement::LocalDestructuring { .. } => {
                    // 解构可以按名称倒序书写。Phase 2 按构造器字段顺序交付，未跟踪的分量可跳过。
                    if let Some(split) = src.typed.destructuring(UnitStatementId::new(src.unit, id))
                    {
                        for (ordinal, component) in split.components().iter().enumerate() {
                            // 消费式拆分只给移动专属分量建槽。已交付时没有清理可用来辨别错绑。
                            if split.mode() == DestructuringMode::Consume
                                && src.typed.copyability(component.ty()) != Copyability::MoveOnly
                            {
                                continue;
                            }
                            sites.insert(
                                component.symbol(),
                                Site {
                                    declaration: bytes(stmt.span()),
                                    initializer: None,
                                    ordinal,
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(file) = src.names.source_units().get(src.unit.index()) {
            for symbol in file.resolution().symbols() {
                if let Some(site) = by_name.remove(&symbol.span()) {
                    sites.insert(UnitSymbolId::new(src.unit, symbol.id()), site);
                }
            }
        }
        Self(sites)
    }

    pub(super) fn matches(&self, input: &Input, bindings: &[Option<UnitSymbolId>]) -> bool {
        let mut previous = None;
        let mut seen = vec![false; bindings.len()];
        for step in &input.blocks[input.entry].statements {
            let local = match step.op {
                Op::Init(local) => local,
                Op::Transfer { to, .. } => to,
                _ => continue,
            };
            let Some(&Some(symbol)) = bindings.get(local) else {
                continue; // 非自有代理不携带声明。
            };
            let Some(site) = self.0.get(&symbol) else {
                return false;
            };
            // 整根转移定位右值，普通初始化定位整个声明。解构多个槽共享语句区间。
            let valid = match step.op {
                Op::Transfer { .. } => site
                    .initializer
                    .is_some_and(|rhs| rhs.start <= step.span.start && step.span.end <= rhs.end),
                _ => site.declaration == step.span,
            };
            if !valid
                || seen[local]
                || previous.is_some_and(|(span, previous)| {
                    span == site.declaration && previous >= site.ordinal
                })
            {
                return false;
            }
            previous = Some((site.declaration, site.ordinal));
            seen[local] = true;
        }
        bindings
            .iter()
            .zip(seen)
            .all(|(symbol, initialized)| symbol.is_none() || initialized)
    }
}
