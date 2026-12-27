//! 顺序容器元素字段的读取、借用与写入（SPEC-1375、SPEC-1380）：`xs[i].id`、`this.items[i].child.name`。
//!
//! place 模型不表示下标之后的字段，因此这里以整个元素作保守的访问范围：地址只求值一次，
//! 冲突按整个元素检查。可复制字段在成员表达式处复制完成；MoveOnly 字段和 String 只读操作
//! 只能由登记了元素共享借用的消费者就地读取。
use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity},
    ownership_checking::{LoanKind, UnitCallArgumentOwnershipKind, UnitOwnershipPlace},
    parser::Expression,
    source::Span,
    type_checking::{BuiltinType, Copyability},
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
    /// 只用于已选择共享借用的 String 操作。保留 typed 字段路径，以整个元素检查冲突，
    /// 不把元素后的字段加入通用 place，也不授予移动、写入或借用返回能力。
    pub(super) fn string_field_element(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let Some(string) = self.typed.types().builtin(BuiltinType::String) else {
            return Ok(None);
        };
        if self.typed.expression_type(self.unit_expression(operand)) != Some(string) {
            return Ok(None);
        }
        self.projected_element(operand)
    }

    /// 只在共享操作数求值成功后登记活跃性所需的元素身份；调用者仍须校验访问权限。
    pub(super) fn receiver_read_place(
        &mut self,
        operand: ExpressionId,
        shared: bool,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        if shared
            && let Some(element) = self.string_field_element(operand)?
            && let Some(place) = self.place(element)?
        {
            let field = self.unit_expression(self.element_read_root(operand)?);
            self.element_field_reads.insert(
                field,
                ElementFieldRead {
                    element,
                    root: place.root(),
                },
            );
            return Ok(Some(place));
        }
        self.loan_place(operand)
    }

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

    /// 析构规划复用求值时已登记的来源，不重新判断成员表达式能否借用。
    pub(super) fn element_read_source(
        &self,
        operand: ExpressionId,
    ) -> Result<ExpressionId, OwnershipCheckingError> {
        let field = self.unit_expression(self.element_read_root(operand)?);
        Ok(self
            .element_field_reads
            .get(&field)
            .map_or(operand, |read| read.element))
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
            && let Some(place) = self.place(element)?
            && self.access_place(&place, AccessKind::Read, span, None, state)?
        {
            self.prove_element_field(member)?;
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
        let mut current = element;
        while let Some(descriptor) = self.element_place_descriptor(current)? {
            if !descriptor.is_mutable() {
                return Ok(false);
            }
            current = descriptor.receiver().expression();
        }
        self.is_mutable_place(element)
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
