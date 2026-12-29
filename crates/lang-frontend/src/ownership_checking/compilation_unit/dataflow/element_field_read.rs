//! 顺序容器元素字段的读取、借用与写入（SPEC-1375、SPEC-1380）：`xs[i].id`、`this.items[i].child.name`。
//!
//! place 模型不表示下标之后的字段，因此这里以整个元素作保守的访问范围：地址只求值一次，
//! 冲突按整个元素检查。可复制字段在成员表达式处复制完成；MoveOnly 字段只能由登记了元素
//! 共享借用的消费者就地读取。
use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity},
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitCallArgumentOwnershipKind, UnitOwnershipPlace,
    },
    parser::Expression,
    source::Span,
    type_checking::{Copyability, NominalKind},
};

use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    OwnershipCheckingError, State, UnitSymbolId, add_parameter_label,
};

/// 已通过检查的元素字段访问：元素地址表达式与容器的根绑定。
#[derive(Clone, Copy)]
pub(super) struct ElementFieldRead {
    pub(super) element: ExpressionId,
    pub(super) root: UnitSymbolId,
}

impl Checker<'_> {
    /// 从具名容器元素出发的字段链所在的元素 place；借用与写入都以它为访问范围。
    /// 临时容器没有具名根，返回 `None`。
    pub(super) fn element_field_place(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        match self.projected_element(expression)? {
            Some(element) => self.place(element),
            None => Ok(None),
        }
    }

    /// 借用操作数的所有者 place：普通 place，或元素字段所在的元素。
    pub(super) fn borrowed_operand_place(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        Ok(match self.place(expression)? {
            Some(place) => Some(place),
            None => self.element_field_place(expression)?,
        })
    }

    /// 元素字段，或元素字段里的容器再取下标（`hs[0].names[1]`）。两者都没有可表示的借用来源，
    /// 消费者按未支持的借用报告，不当作内部错误。
    pub(super) fn projects_into_element(
        &self,
        expression: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        if self.is_element_field_projection(expression)? {
            return Ok(true);
        }
        match self.element_place_descriptor(expression)? {
            Some(descriptor) => {
                self.is_element_field_projection(descriptor.receiver().expression())
            }
            None => Ok(false),
        }
    }

    /// 临时容器没有具名根，读取其元素字段（`make()[0].n`）时给出结构化诊断。
    pub(super) fn reject_unnamed_element_field(
        &mut self,
        span: Span,
    ) -> Result<(), OwnershipCheckingError> {
        self.emit_borrow_binding_diagnostic(
            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
            "reading a field of a container element without a named owner is not yet supported",
            span,
        )
    }

    /// 下标读取所访问的具名根：元素自身的 place，或 `hs[0].xs[1]` 中内层容器所在的外层元素。
    pub(super) fn index_read_root(
        &self,
        index: ExpressionId,
    ) -> Result<Option<UnitSymbolId>, OwnershipCheckingError> {
        if let Some(place) = self.place(index)? {
            return Ok(Some(place.root()));
        }
        let Some(descriptor) = self.element_place_descriptor(index)? else {
            return Ok(None);
        };
        Ok(self
            .element_field_place(descriptor.receiver().expression())?
            .map(|place| place.root()))
    }

    /// 方法 receiver 的借用 place。元素字段只能作共享借用的 receiver，独占或按值 receiver 返回
    /// `None`，由调用方按未支持拒绝。登记先于访问检查：检查失败必有诊断，不会进入后端。
    pub(super) fn receiver_loan_place(
        &mut self,
        expression: ExpressionId,
        kind: UnitCallArgumentOwnershipKind,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        if self.is_element_field_projection(expression)? {
            if kind != UnitCallArgumentOwnershipKind::SharedLoan {
                return Ok(None);
            }
            self.prove_element_field(expression)?;
        }
        self.loan_place(expression)
    }

    /// 消费者已在元素上取得访问权，登记该字段；未登记的成员仍按 `IndexPlace` 暂缓，不会进入后端。
    pub(super) fn prove_element_field(
        &mut self,
        expression: ExpressionId,
    ) -> Result<(), OwnershipCheckingError> {
        let Some(element) = self.projected_element(expression)? else {
            return Ok(());
        };
        let Some(place) = self.place(element)? else {
            return Ok(());
        };
        self.element_field_reads.insert(
            self.unit_expression(self.ungrouped_member(expression)),
            ElementFieldRead {
                element,
                root: place.root(),
            },
        );
        Ok(())
    }

    /// 已登记的元素字段访问；分组括号透明。
    pub(super) fn proven_element_field(
        &self,
        expression: ExpressionId,
    ) -> Option<ElementFieldRead> {
        self.element_field_reads
            .get(&self.unit_expression(self.ungrouped_member(expression)))
            .copied()
    }

    fn ungrouped_member(&self, mut expression: ExpressionId) -> ExpressionId {
        while let Ok(node) = self.parsed.ast().expressions().get(expression)
            && let Expression::Group { expression: inner } = node.payload()
        {
            expression = *inner;
        }
        expression
    }

    /// 元素字段成员的求值；`None` 表示不是元素字段，或仍需由消费者证明借用。
    // 独立且不内联：表达式遍历逐层递归，分支内的临时值会累加到每层栈帧。
    #[inline(never)]
    pub(super) fn check_element_field(
        &mut self,
        member: ExpressionId,
        span: Span,
        state: State,
        usage: ExpressionUse,
    ) -> Result<Result<Flows, State>, OwnershipCheckingError> {
        let Some(element) = self.projected_element(member)? else {
            return Ok(Err(state));
        };
        let copyability = self
            .typed
            .expression_type(self.unit_expression(member))
            .map(|ty| self.typed.copyability(ty));
        match (copyability, usage) {
            // 地址在这里求值一次，借用由调用、运算或赋值在元素上检查并登记。
            (Some(Copyability::Copyable | Copyability::MoveOnly), ExpressionUse::Place { .. }) => {
                self.check_expression(
                    element,
                    state,
                    ExpressionUse::Place {
                        parameter_span: None,
                    },
                )
                .map(Ok)
            }
            (Some(Copyability::Copyable), _) => self
                .check_element_copy_field(member, element, span, state)
                .map(Ok),
            (Some(Copyability::MoveOnly), ExpressionUse::Consume { parameter_span }) => self
                .reject_element_field_move(element, span, parameter_span, state)
                .map(Ok),
            _ => Ok(Err(state)),
        }
    }

    /// 只有地址正常求值且没有访问冲突时才登记读取；否则保留原有诊断或暂缓。
    fn check_element_copy_field(
        &mut self,
        member: ExpressionId,
        element: ExpressionId,
        span: Span,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(address) = self.qualified_element_address(element)? else {
            return Ok(Flows::next(state));
        };
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.evaluate_element_address(address, state)?;
        if self.diagnostics.len() == diagnostic_count
            && let Some(state) = flows.next.as_mut()
        {
            let Some(place) = self.place(element)? else {
                self.reject_unnamed_element_field(span)?;
                return Ok(flows);
            };
            if self.access_place(&place, AccessKind::Read, span, None, state)? {
                self.prove_element_field(member)?;
            }
        }
        Ok(flows)
    }

    /// 移出 MoveOnly 字段会在容器元素里留下空洞（Guide 12）。
    fn reject_element_field_move(
        &mut self,
        element: ExpressionId,
        span: Span,
        parameter_span: Option<Span>,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.check_expression(
            element,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        let Some(state) = flows.next.as_mut() else {
            return Ok(flows);
        };
        if self.diagnostics.len() != diagnostic_count {
            return Ok(flows);
        }
        let place = self.place(element)?;
        if let Some(place) = &place
            && !self.access_place(place, AccessKind::Move, span, parameter_span, state)?
        {
            return Ok(flows);
        }
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.codes.container_element_move,
            "cannot move a non-Copyable field out of a sequential container element",
            span,
        )?;
        if let Some(place) = place {
            diagnostic.add_label(
                self.sources,
                self.symbol_span(place.root())?,
                "container owner remains responsible for every initialized element",
            )?;
        }
        add_parameter_label(self.sources, &mut diagnostic, parameter_span)?;
        self.diagnostics.push(diagnostic);
        Ok(flows)
    }

    /// 元素字段是否可写：从元素到根的每一层容器都必须允许独占元素（`List` 不允许），
    /// 根绑定不能是共享借用。
    pub(super) fn is_mutable_element(
        &self,
        element: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(self.elements_allow_exclusive(element)? && self.is_mutable_place(element)?)
    }

    /// `element` 不是容器元素，或从它向外的每一层容器都允许独占元素；`List` 与 `View` 不允许。
    pub(super) fn elements_allow_exclusive(
        &self,
        element: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        let mut current = element;
        while let Some(descriptor) = self.element_place_descriptor(current)? {
            if !descriptor.is_mutable() {
                return Ok(false);
            }
            current = descriptor.receiver().expression();
        }
        Ok(true)
    }

    /// `inout` 接收者是否可独占：元素还要求沿途的容器都允许独占。
    pub(super) fn is_mutable_receiver_place(
        &self,
        expression: crate::ast::ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        if !self.elements_allow_exclusive(expression)? {
            return Ok(false);
        }
        if self.expression_nominal_kind(expression) == Some(NominalKind::Class) {
            let Some(place) = self.place(expression)? else {
                return Ok(false);
            };
            return Ok(self
                .bindings
                .get(&place.root())
                .is_none_or(|binding| binding.kind() != OwnershipBindingKind::Shared));
        }
        self.is_mutable_place(expression)
    }

    /// `xs[i].f = v`：receiver 与 index 先各求值一次并形成元素 place，右值求值期间元素保持
    /// 共享借用。右值可以读取容器；改动或移走容器会使该 place 失效，报 L0135。
    pub(super) fn check_element_field_value(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.check_expression(
            target,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        let Some(mut next) = flows.next.take() else {
            return Ok(flows);
        };
        let owner = ActiveLoanOwner::BinaryRead(self.unit_expression(assignment));
        let span = self.parsed.ast().expressions().get(target)?.span();
        if self.diagnostics.len() == diagnostic_count
            && let Some(place) = self.element_field_place(target)?
        {
            if !self.access_place(&place, AccessKind::SharedLoan, span, None, &mut next)? {
                flows.next = Some(next);
                return Ok(flows);
            }
            next.loans.push(ActiveLoan {
                owner,
                target: ActiveLoanTarget::Place(self.canonical_borrow_place(&place, &next)),
                kind: LoanKind::Shared,
                reserved: false,
                origin: span,
            });
        }
        flows.merge(self.check_escaping_expression(
            value,
            next,
            ExpressionUse::Consume {
                parameter_span: None,
            },
        )?);
        for state in flows.states_mut() {
            state.loans.retain(|loan| loan.owner != owner);
        }
        Ok(flows)
    }
}
