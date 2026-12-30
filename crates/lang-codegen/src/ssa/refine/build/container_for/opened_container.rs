//! SPEC-1572：判空后的可空容器在遍历其一个元素、又改写兄弟元素时，载荷不能在循环体内取出。
//! 循环开始前取出一次载荷，循环期间绑定就是非空容器，离开循环后放回可空绑定。
use lang_frontend::{
    ast::ExpressionId, name_resolution::UnitSymbolId, ownership_checking::UnitClosureCaptureSource,
    parser::Expression, source::Span, type_checking::UnitTypeId,
};

use super::super::{Builder, container::narrowed_owner::MutationOwner};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::EntityType,
};

impl Builder<'_, '_> {
    /// `source` 是判空绑定的一个元素（或元素内字段），且循环体改写同一绑定时取出载荷。
    pub(super) fn open_iterated_container(
        &mut self,
        source: ExpressionId,
        region: Span,
    ) -> Result<Option<MutationOwner>, LoweringError> {
        let Some(path) = self.inputs.element_path(source) else {
            return Ok(None);
        };
        let root = self.ungrouped_expr(path.container)?;
        let Some(symbol) = self
            .inputs
            .typed
            .non_null_use(self.unit(root))
            .map(|fact| fact.symbol())
            .filter(|&symbol| {
                self.bindings.contains_key(&symbol)
                    // 返回借用的函数从借用本身收尾，不经过放回载荷的出口。
                    || self.inout_loan(symbol).is_some() && self.inputs.borrow_return.is_none()
            })
        else {
            return Ok(None);
        };
        if self.iterates_inside(root)? || !self.opens_inside(symbol, region)? {
            return Ok(None);
        }
        let owner = self.mutation_owner(root, symbol, region)?;
        if owner.nullable.is_none() {
            return Ok(None);
        }
        if self.borrowed.remove(&symbol).is_some() {
            self.opened_lent.push(owner);
        }
        self.bindings.insert(symbol, owner.slot);
        Ok(Some(owner))
    }

    /// 循环出口：绑定重新指向可空存储，载荷放回并重新取得判空视图。循环内离开函数的路径
    /// 不经过这里：自有载荷已按绑定析构，`inout` 形参的载荷在返回前放回调用方。
    pub(super) fn close_iterated_container(
        &mut self,
        owner: MutationOwner,
        span: Span,
    ) -> Result<(), LoweringError> {
        if let Some((symbol, binding, _)) = owner.nullable {
            if matches!(self.body.slots[binding.0], EntityType::Loan { .. }) {
                self.opened_lent.pop();
                self.bindings.remove(&symbol);
                self.borrowed.insert(symbol, binding);
            } else {
                self.bindings.insert(symbol, binding);
            }
        }
        if self.block.is_some() {
            self.finish_mutation(owner, span)?;
        }
        Ok(())
    }

    /// `symbol` 的载荷是否已由外围循环取出，绑定此时直接持有非空值。
    pub(in crate::ssa::refine::build) fn opened_container(
        &self,
        symbol: UnitSymbolId,
        narrowed: UnitTypeId,
    ) -> Result<bool, LoweringError> {
        let Some(slot) = self.bindings.get(&symbol) else {
            return Ok(false);
        };
        let inner = self.ssa_type(self.c(narrowed), self.inputs.span)?;
        Ok(self.body.slots[slot.0] == EntityType::Value(inner))
    }

    /// 循环体改写 `symbol` 的元素，且只经下标或成员使用它。其余用法（再次判空、整体传递、
    /// 闭包捕获）需要可空存储，仍不支持。
    fn opens_inside(&self, symbol: UnitSymbolId, region: Span) -> Result<bool, LoweringError> {
        let inside = |span: Span| {
            span.source_id() == region.source_id()
                && region.start() <= span.start()
                && span.end() <= region.end()
        };
        let mut writes = false;
        let mut whole = self.inputs.owned.captures().iter().any(|capture| {
            capture.lambda().source_unit() == self.inputs.source_unit
                && inside(capture.reference_span())
                && capture.source() == UnitClosureCaptureSource::Symbol(symbol)
        });
        let mut uses = Vec::new();
        let mut projected = Vec::new();
        for (expression, node) in self.inputs.parsed.ast().expressions().iter() {
            if !inside(node.span()) {
                continue;
            }
            writes |= self
                .mutated_receiver(expression, node.payload())
                .is_some_and(|receiver| self.element_of(receiver, symbol));
            if let Expression::Call { arguments, .. } = node.payload() {
                writes |= arguments.iter().any(|argument| {
                    argument.mode_marker.is_some() && self.element_of(argument.value, symbol)
                });
            }
            match node.payload() {
                Expression::Index { receiver, .. }
                | Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } => projected.push(self.ungrouped_expr(*receiver)?),
                Expression::Name if self.names(expression, symbol) => uses.push(expression),
                _ => {}
            }
        }
        whole |= uses.iter().any(|used| !projected.contains(used));
        if writes && whole {
            return Err(error(LoweringErrorKind::UnsupportedNode, region));
        }
        Ok(writes)
    }

    /// `place` 是绑定 `symbol` 的容器本身，或它的某个元素（含元素内字段）。
    fn element_of(&self, place: ExpressionId, symbol: UnitSymbolId) -> bool {
        let container = self
            .inputs
            .element_path(place)
            .map_or(place, |path| path.container);
        self.names(container, symbol)
    }

    fn names(&self, expression: ExpressionId, symbol: UnitSymbolId) -> bool {
        self.container_binding(expression) == Some(symbol)
    }

    /// 以具名绑定直接写出的容器。
    pub(super) fn container_binding(&self, container: ExpressionId) -> Option<UnitSymbolId> {
        let root = self.ungrouped_expr(container).ok()?;
        match self.node(root).ok()? {
            (Expression::Name, span) => self.reference(span).ok(),
            _ => None,
        }
    }
}
