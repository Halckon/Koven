//! SPEC-1474：从同轮语法和名称解析取得声明，不从待核对的投影反推。
use super::{FrontendDiag, HashMap, K02Outcome, LinearRejection, UnitSymbolId};
use crate::{
    ownership_checking::kernel_projection::source::{Source, bytes},
    parser::{Expression, Item, NameMarker, ParameterModeMarker, Statement},
    type_checking::{Copyability, DestructuringMode, UnitCallTarget, UnitStatementId},
};
use lang_frontend_kernel::input::{Input, Op, Span};

struct Site {
    declaration: Span,
    initializer: Option<Span>,
    ordinal: usize,
}

pub(super) struct Declarations {
    sites: HashMap<UnitSymbolId, Site>,
    parameters: HashMap<Span, (crate::ast::ExpressionId, crate::source::Span)>,
}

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
        let mut parameters = HashMap::new();
        // 只读 Phase 2 的已选签名，不用诊断自身或恢复期间留下的前端交付记录推断形参。
        for (id, node) in src.ast.expressions().iter() {
            let Expression::Call { arguments, .. } = node.payload() else {
                continue;
            };
            let Some(call) = src.typed.call(src.id(id)) else {
                continue;
            };
            let UnitCallTarget::Declaration(target) = call.target() else {
                continue;
            };
            if call.receiver().is_some() {
                continue;
            }
            let signature = src
                .typed
                .signatures()
                .declaration(target)
                .and_then(|d| d.callable());
            for binding in call.arguments() {
                if let Some(arg) = arguments.get(binding.argument_index())
                    && let Ok(value) = src.expression(arg.value)
                    && let Ok(inner) = src.ungroup(arg.value).and_then(|id| src.expression(id))
                    && matches!(inner.payload(), Expression::Name)
                    && let Some(parameter) =
                        signature.and_then(|s| s.parameters().get(binding.parameter_index()))
                {
                    let site = (id, parameter.span());
                    // 透明分组不改变根，但共享冲突使用包含括号的实参区间。
                    parameters.insert(bytes(value.span()), site);
                    // L0131 指向括号内的名称。
                    if inner.span() != value.span() {
                        parameters.insert(bytes(inner.span()), site);
                    }
                    // 已移出的 inout 实参定位名称，独占冲突定位显式 &。
                    if let Some(ParameterModeMarker::Inout(marker)) = arg.mode_marker {
                        parameters.insert(bytes(marker), site);
                    }
                }
            }
        }
        Self { sites, parameters }
    }

    pub(super) fn parameter_difference(
        &self,
        index: usize,
        rejection: &LinearRejection,
        diagnostic: &FrontendDiag,
    ) -> Option<K02Outcome> {
        let &(call, expected) = self.parameters.get(&rejection.span)?;
        let labels = &diagnostic.argument_labels;
        match rejection.code {
            "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => {}
            "LOAN_CONFLICT" => {
                let origin = rejection.conflict?;
                // 只收紧同一调用中直接名称实参之间的冲突，外部持有的借用沿用原检查。
                if self.parameters.get(&origin)?.0 != call {
                    return None;
                }
                let at = (origin.start, origin.end);
                if labels.conflict != Some(at) {
                    return Some(K02Outcome::DiagnosticLabelDiffers {
                        index,
                        code: diagnostic.code.clone(),
                        expected_label: at,
                        frontend_labels: labels.conflict.into_iter().collect(),
                    });
                }
            }
            _ => return None,
        }
        (labels.parameter != Some(expected)).then(|| K02Outcome::DiagnosticLabelDiffers {
            index,
            code: diagnostic.code.clone(),
            expected_label: (expected.start(), expected.end()),
            frontend_labels: labels
                .parameter
                .filter(|span| span.source_id() == expected.source_id())
                .map(|span| (span.start(), span.end()))
                .into_iter()
                .collect(),
        })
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
            let Some(site) = self.sites.get(&symbol) else {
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
