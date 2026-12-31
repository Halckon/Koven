//! Admit shared container element reads using their exact operand loan place.
use super::*;
use crate::ssa::refine::element_field_path::ElementFieldStep;

impl Checker<'_, '_> {
    /// `xs[i]` 的下标位置；`ps[i].rs[j]` 还包括沿途各层的下标。
    fn element_index_spans(&self, value: ExpressionId) -> Vec<Span> {
        let mut indices = Vec::new();
        if self.inputs.is_element_within_field(value)
            && let Some(path) = self.inputs.element_path(value)
        {
            indices.extend(path.steps.iter().filter_map(|step| match step {
                ElementFieldStep::Element(element) => Some(element.index().expression()),
                ElementFieldStep::Field(_) => None,
            }));
        } else if let Some(element) = self.inputs.borrowed_element(self.id(self.ungrouped(value))) {
            indices.push(element.index.expression());
        }
        let expressions = self.inputs.parsed.ast().expressions();
        indices
            .into_iter()
            .filter_map(|index| Some(expressions.get(index).ok()?.span()))
            .collect()
    }

    /// `f(xs[i])` borrows the element place, including zero-sized elements.
    pub(in crate::ssa::refine::subset) fn borrowed_container_element(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Ok(call_node) = self.inputs.parsed.ast().expressions().get(call) else {
            return false;
        };
        let display_target = self
            .inputs
            .shared_display_receiver(self.id(call), self.id(value));
        // 下标在借出元素之前求值，其中的提前退出不越过任何元素借用（SPEC-1563）。
        let index_spans = self.element_index_spans(value);
        if display_target.is_none()
            && self.span_has_unhandled_control_transfer(call_node.span(), None, |id| {
                self.inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(id)
                    .is_ok_and(|node| {
                        let span = node.span();
                        // 其余实参提前退出时，先归还本次调用已取得的借用（SPEC-1575）。
                        !matches!(node.payload(), Expression::Call { .. })
                            && self.pending_call_loans_end_on(id)
                            || index_spans.iter().any(|index| {
                                index.start() <= span.start() && span.end() <= index.end()
                            })
                    })
            })
        {
            return false;
        }
        let root = self.ungrouped(value);
        let id = self.id(root);
        let Some(descriptor) = self.inputs.borrowed_element(id) else {
            return false;
        };
        let Some(container_ty) = self.expression_type_of(descriptor.receiver) else {
            return false;
        };
        let element_ty = self.c(descriptor.element);
        let expected = if descriptor.range {
            self.range_view_element(container_ty)
        } else {
            self.container_element(container_ty)
        };
        if element_ty != parameter
            || expected != Some(element_ty)
            || self.expression_type_of(id) != Some(element_ty)
        {
            return false;
        }
        let inner = descriptor.receiver.expression();
        if self.inputs.is_element_within_field(root) {
            return self.element_within_field(call, value, inner, container_ty);
        }
        // `g[0][1]`：借用以最外层容器为根，中间各层元素同样只就地借用。
        let (receiver, container_ty) = match self.inputs.element_path(inner) {
            Some(path) if path.only_elements() => {
                let Some(outer_ty) = self.expression_type_of(self.id(path.container)) else {
                    return false;
                };
                (path.container, outer_ty)
            }
            _ => (inner, container_ty),
        };
        let owner = self.named_container_owner(receiver, container_ty, true);
        if descriptor.range && owner.is_none() {
            return false;
        }
        let symbol = owner
            .or_else(|| {
                self.named_container_binding(receiver, container_ty)
                    .filter(|&symbol| self.parameter_mode(symbol) == Some(ParameterMode::Inout))
            })
            .or_else(|| {
                self.narrowed_container(receiver, container_ty)
                    .then(|| self.reference(self.ungrouped(receiver)))
                    .flatten()
            });
        let projected = self.borrowed_container_field(receiver, container_ty);
        // A direct current-receiver field is itself the ownership root, with
        // no additional field step before the terminal element.
        let current = self.current_container_field(receiver, container_ty);
        let symbol = symbol.or(current);
        // `f(xss[i][j])`：外层元素只借用，地址事实须从同一具名根逐层到达该元素。
        let nested = if symbol.is_none() && projected.is_none() {
            self.nested_element_root(receiver)
        } else {
            None
        };
        if nested.is_some() && !self.nested_element_container(receiver) {
            return false;
        }
        let rc_value = self
            .inputs
            .rc_value_access(receiver)
            .filter(|&(rc_root, payload)| {
                payload == container_ty
                    && self.storage_type(payload)
                    && self.rc_operation_on_owner(rc_root).is_some()
            })
            .map(|(rc_root, _)| rc_root);
        let index = descriptor.index.expression();
        if projected.is_some() || current.is_some() || rc_value.is_some() {
            // 提前退出先归还为求下标而借用的字段；下标本身须能正常完成。
            if self.inputs.typed.expression_falls_through(self.id(index)) != Some(true) {
                return false;
            }
        } else if symbol.is_none()
            && (receiver != inner || nested.is_none() && !self.expression(receiver))
        {
            return false;
        }
        if receiver != inner && !self.nested_container(inner) {
            return false;
        }
        let rooted = |place: &lang_frontend::ownership_checking::UnitOwnershipPlace| {
            if let Some(rc_root) = rc_value {
                return self
                    .inputs
                    .typed
                    .rc_operation(self.id(rc_root))
                    .is_some_and(|op| {
                        self.reference(self.ungrouped(op.receiver().expression()))
                            == Some(place.root())
                    });
            }
            let Some((fields, elements)) = place.as_terminal_element_path() else {
                // Borrow bindings carry the origin of the whole container. The
                // element index is supplied by the checked descriptor above.
                return symbol.is_some_and(|binding| {
                    self.for_borrowed.contains(&binding)
                        && self.inputs.owned.borrow_results().bindings().iter().any(|fact| {
                            fact.binding() == binding
                                && matches!(fact.origin(), UnitLoanTarget::Place(origin) if origin == place)
                        })
                });
            };
            if let Some((root, depth)) = nested {
                return place.root() == root && fields.is_empty() && elements.len() == depth + 1;
            }
            match (symbol, projected) {
                (Some(root), None) => place.root() == root && fields.is_empty(),
                (None, Some((root, field))) => place.root() == root && fields == [field],
                _ => false,
            }
        };
        let is_temporary =
            symbol.is_none() && projected.is_none() && nested.is_none() && rc_value.is_none();
        let receiver_target =
            display_target.or_else(|| self.shared_element_receiver(self.id(call), self.id(value)));
        let loan_ok = self.inputs.owned.loans().iter().any(|loan| {
            loan.call() == self.id(call)
                && (loan.argument() == self.id(value) || loan.argument() == id)
                && loan.kind() == LoanKind::Shared
                && match loan.target() {
                    UnitLoanTarget::Place(place) => rooted(place),
                    UnitLoanTarget::Temporary(_) => is_temporary,
                    _ => false,
                }
        }) || receiver_target.is_some_and(|target| match target {
            UnitReceiverOwnershipTarget::Place(place) => rooted(place),
            UnitReceiverOwnershipTarget::Temporary(_) => is_temporary,
            _ => false,
        });
        let ok = loan_ok && self.is_int_index(index) && self.expression(index);
        self.migrated |= ok;
        ok
    }

    /// SPEC-1574：`f(ps[1].rs[0])`、`ps[1].rs[0].show()`。前端登记最外层元素的共享借用，构造端沿
    /// 字段与下标逐层借到内层元素。
    fn element_within_field(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        container: ExpressionId,
        container_ty: UnitTypeId,
    ) -> bool {
        let (call, operand, root) = (
            self.id(call),
            self.id(value),
            self.id(self.ungrouped(value)),
        );
        let is_operand = |id| id == operand || id == root;
        let lent = self.inputs.owned.loans().iter().any(|loan| {
            loan.call() == call
                && is_operand(loan.argument())
                && loan.kind() == LoanKind::Shared
                && matches!(loan.target(), UnitLoanTarget::Place(place) if place.element().is_some())
        }) || self.inputs.owned.receiver_fact(call).is_some_and(|fact| {
            fact.kind() == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::SharedLoan
                && matches!(fact.source(), lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(id)
                    if is_operand(id))
                && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                    if place.element().is_some())
        });
        let Some(index) = self
            .inputs
            .borrowed_element(root)
            .map(|element| element.index)
        else {
            return false;
        };
        let ok = lent
            && self.inputs.typed.expression_falls_through(index) == Some(true)
            && self.is_int_index(index.expression())
            && self.expression(index.expression())
            && if self.inputs.is_field_projection(container) {
                self.stable_index_field_type(container) == Some(container_ty)
            } else {
                self.nested_container(container)
            };
        self.migrated |= ok;
        ok
    }

    /// `xs[i].id` 的父元素：具名、判空收窄或字段中的容器。元素只在读取字段期间借用，没有
    /// 登记借用事实；下标中的 `return`、`?` 等退出先归还为求下标而持有的借用。
    pub(in crate::ssa::refine::subset) fn element_field_parent(
        &mut self,
        expression: ExpressionId,
    ) -> Option<UnitTypeId> {
        let (descriptor, range) = self
            .inputs
            .value_element(self.id(self.ungrouped(expression)))?;
        let container_ty = self.expression_type_of(descriptor.receiver())?;
        let element_ty = self.c(descriptor.element_type());
        let expected = if range {
            self.range_view_element(container_ty)
        } else {
            self.container_element(container_ty)
        };
        if descriptor.receiver().source_unit() != self.inputs.source_unit
            || descriptor.index().source_unit() != self.inputs.source_unit
            || expected != Some(element_ty)
            || self.expression_type(expression) != Some(element_ty)
        {
            return None;
        }
        let receiver = descriptor.receiver().expression();
        let known = if self.inputs.is_field_projection(receiver) {
            self.stable_index_field_type(receiver) == Some(container_ty)
        } else if self
            .inputs
            .typed
            .element_place(self.id(self.ungrouped(receiver)))
            .is_some()
        {
            // `xs[i][j].id`：外层元素同样只在读取期间借用。
            self.element_field_parent(receiver) == Some(container_ty)
        } else {
            self.named_container_binding(receiver, container_ty)
                .is_some()
                || self.narrowed_container(receiver, container_ty)
        };
        let index = descriptor.index().expression();
        (known
            && self
                .inputs
                .typed
                .expression_falls_through(descriptor.index())
                == Some(true)
            && self.is_int_index(index)
            && self.expression(index))
        .then_some(element_ty)
    }

    /// 元素作共享接收者时登记的来源：内建文本扩展，或元素类型的成员（SPEC-1575）。
    fn shared_element_receiver(
        &self,
        call: lang_frontend::type_checking::UnitExpressionId,
        operand: lang_frontend::type_checking::UnitExpressionId,
    ) -> Option<&UnitReceiverOwnershipTarget> {
        use lang_frontend::{
            ownership_checking::UnitReceiverOwnershipKind,
            type_checking::{UnitCallReceiverOrigin, UnitCallTarget},
        };
        let descriptor = self.inputs.typed.call(call)?;
        match descriptor.target() {
            UnitCallTarget::Declaration(declaration) => {
                self.inputs
                    .typed
                    .signatures()
                    .declaration(declaration)?
                    .callable()?
                    .trusted_extension()?;
            }
            UnitCallTarget::Symbol(_) => {}
            _ => return None,
        }
        let receiver = descriptor.receiver()?;
        let source = UnitCallReceiverOrigin::Expression(operand);
        let fact = self.inputs.owned.receiver_fact(call)?;
        (receiver.mode() == ParameterMode::Borrow
            && receiver.origin() == source
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && fact.source() == source
            && fact.receiver_type() == receiver.ty())
        .then_some(fact.target())
    }

    fn current_container_field(
        &mut self,
        receiver: ExpressionId,
        ty: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        use lang_frontend::type_checking::UnitAggregateProjectionReceiver;
        let current = self.inputs.receiver?;
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))?;
        match projection.receiver() {
            UnitAggregateProjectionReceiver::This(owner) if owner == current.owner => {}
            UnitAggregateProjectionReceiver::Expression(owner) => {
                let root = self.ungrouped(owner.expression());
                let node = self.inputs.parsed.ast().expressions().get(root).ok()?;
                if owner.source_unit() != self.inputs.source_unit
                    || !matches!(node.payload(), Expression::This)
                    || self.reference(root).is_some()
                {
                    return None;
                }
            }
            _ => return None,
        }
        (self.stable_index_field_type(receiver) == Some(ty)).then_some(projection.field())
    }

    pub(super) fn borrowed_container_field(
        &mut self,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
    ) -> Option<(UnitSymbolId, UnitSymbolId)> {
        use lang_frontend::type_checking::UnitAggregateProjectionReceiver;
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))?;
        if self.borrowed_enum_payload(projection) != Some(true)
            && self.stable_index_field_type(receiver) != Some(container_ty)
        {
            return None;
        }
        let UnitAggregateProjectionReceiver::Expression(owner) = projection.receiver() else {
            return None;
        };
        Some((
            self.reference(self.ungrouped(owner.expression()))?,
            projection.field(),
        ))
    }
}
