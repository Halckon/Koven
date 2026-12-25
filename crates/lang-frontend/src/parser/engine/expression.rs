use super::expression_kernel::*;
use super::*;

impl Parser<'_> {
    pub(super) fn parse_expression_bp(
        &mut self,
        minimum_precedence: u8,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        self.enter_recursion()?;
        let result = self.parse_expression_bp_inner(minimum_precedence, stops);
        self.recursion_depth -= 1;
        result
    }

    pub(super) fn parse_expression_bp_inner(
        &mut self,
        minimum_precedence: u8,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let mut left = self.parse_prefix(stops)?;
        let mut seen_non_associative = [false; 4];

        loop {
            let current = self.current()?;
            if stops.contains(current)
                || self.at_when_operand_boundary(stops)?
                || self.at_block_expression_line_break(left, stops)?
            {
                break;
            }
            if stops.when_entry_body.is_some()
                && is_when_body_line_break_infix_stop_kind(current.kind())
                && self
                    .gap_has_line_break(self.expression_span(left)?.end(), current.span().start())?
            {
                break;
            }

            if let Some(combination) = self.unsupported_operator()? {
                let left_span = self.expression_span(left)?;
                self.emit(
                    codes::UNSUPPORTED_OPERATOR,
                    "unsupported operator",
                    combination,
                )?;
                self.bump()?;
                self.bump()?;
                let end = if self.can_start_expression(self.current()?) {
                    // 只消费当前组合紧邻的一个 prefix/postfix operand；外层 Pratt loop 继续
                    // 处理后续组合，避免平坦错误序列被实现成递归链。
                    let right = self.parse_prefix(stops)?;
                    self.expression_span(right)?.end()
                } else {
                    combination.end()
                };
                left =
                    self.add_expression(self.span(left_span.start(), end)?, Expression::Error)?;
                continue;
            }

            let Some(rule) = self.infix_rule(current)? else {
                break;
            };
            if rule.precedence < minimum_precedence {
                break;
            }

            if let Some(group) = rule.non_associative_group {
                let slot = group as usize;
                if seen_non_associative[slot] {
                    let operator = self.bump()?;
                    self.emit(
                        codes::NON_ASSOCIATIVE_CHAIN,
                        "non-associative operator chain",
                        operator.span(),
                    )?;
                    let right = self.consume_rule_right(rule, stops)?;
                    let right_end = match right {
                        ParsedRight::Expression(id) => self.expression_span(id)?.end(),
                        ParsedRight::Type(id) => self.type_span(id)?.end(),
                    };
                    let error_span = self.span(operator.span().start(), right_end)?;
                    self.add_expression(error_span, Expression::Error)?;
                    let left_span = self.expression_span(left)?;
                    left = self.add_expression(
                        self.span(left_span.start(), right_end)?,
                        Expression::Error,
                    )?;
                    continue;
                }
                seen_non_associative[slot] = true;
            }

            let operator = self.bump()?;
            left = self.build_infix(left, operator.span(), rule, stops)?;
        }
        Ok(left)
    }

    pub(super) fn parse_prefix(
        &mut self,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        if self.at_when_operand_boundary(stops)? {
            return self.recover_missing_when_prefix();
        }
        self.enter_recursion()?;
        let result = self.parse_prefix_inner(stops);
        self.recursion_depth -= 1;
        result
    }

    fn recover_missing_when_prefix(&mut self) -> Result<ExpressionId, ParserInternalError> {
        let at = self.empty_at(self.current()?.span().start())?;
        self.emit(codes::EXPECTED_EXPRESSION, "expected expression", at)?;
        // The missing operand contributes no bytes to the preceding arm.
        let end = self.empty_at(self.previous_significant_end())?;
        self.add_expression(end, Expression::Error)
    }

    pub(super) fn parse_prefix_inner(
        &mut self,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        if let Some(combination) = self.unsupported_operator()? {
            self.emit(
                codes::UNSUPPORTED_OPERATOR,
                "unsupported operator",
                combination,
            )?;
            self.bump()?;
            self.bump()?;
            let end = if self.can_start_expression(self.current()?) {
                let operand = self.parse_expression_bp(PREC_PREFIX, stops)?;
                self.expression_span(operand)?.end()
            } else {
                combination.end()
            };
            return self.add_expression(self.span(combination.start(), end)?, Expression::Error);
        }

        let current = self.current()?;
        let operator = prefix_operator_for_kind(current.kind());
        if let Some(operator) = operator {
            let operator_span = self.bump()?.span();
            let operand = self.parse_expression_bp(PREC_PREFIX, stops)?;
            let operand_span = self.expression_span(operand)?;
            return self.add_expression(
                self.span(operator_span.start(), operand_span.end())?,
                Expression::Prefix {
                    operator,
                    operator_span,
                    operand,
                },
            );
        }

        let primary = self.parse_primary(stops)?;
        self.parse_postfix(primary, stops)
    }

    pub(super) fn parse_primary(
        &mut self,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let current = self.current()?;
        if matches!(
            current.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace))
        ) {
            return self.parse_lambda(None, stops);
        }
        if self.current_identifier_is("move")? && self.peek_is_symbol(1, Symbol::LeftBrace) {
            let move_span = self.bump()?.span();
            return self.parse_lambda(Some(move_span), stops);
        }
        if self.explicit_block_start(current)? {
            let block_span = self.bump()?.span();
            self.emit(
                codes::EXPECTED_EXPRESSION,
                "explicit `block { ... }` is a statement, not an expression",
                block_span,
            )?;
            let body = self.parse_block_statement(stops)?;
            let end = self.statement_span(body)?.end();
            return self.add_expression(self.span(block_span.start(), end)?, Expression::Error);
        }
        if (stops.contains(current) && !control_expression_start_kind(current.kind()))
            || self.at_block_statement_separator(current, stops)?
        {
            let span = self.empty_at(current.span().start())?;
            self.emit(codes::EXPECTED_EXPRESSION, "expected expression", span)?;
            return self.add_expression(span, Expression::Error);
        }

        match current.kind() {
            LexemeKind::Token(TokenKind::Keyword(Keyword::If)) => self.parse_if(stops),
            LexemeKind::Token(TokenKind::Keyword(Keyword::When)) => self.parse_when(stops),
            LexemeKind::Token(TokenKind::Keyword(Keyword::Return)) => self.parse_return(stops),
            LexemeKind::Token(TokenKind::Keyword(Keyword::Break)) => {
                let keyword_span = self.bump()?.span();
                self.add_expression(keyword_span, Expression::Break { keyword_span })
            }
            LexemeKind::Token(TokenKind::Keyword(Keyword::Continue)) => {
                let keyword_span = self.bump()?.span();
                self.add_expression(keyword_span, Expression::Continue { keyword_span })
            }
            LexemeKind::Token(TokenKind::Keyword(Keyword::Super)) => self.parse_super(stops),
            LexemeKind::Token(TokenKind::Identifier) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::Name)
            }
            LexemeKind::Token(TokenKind::IntegerLiteral(suffix)) => {
                let span = self.bump()?.span();
                let kind = match suffix {
                    IntegerLiteralSuffix::None => IntegerLiteralKind::Unsuffixed,
                    IntegerLiteralSuffix::Long => IntegerLiteralKind::Long,
                    IntegerLiteralSuffix::Unsigned => IntegerLiteralKind::Unsigned,
                    IntegerLiteralSuffix::UnsignedLong => IntegerLiteralKind::UnsignedLong,
                };
                self.add_expression(span, Expression::Literal(LiteralKind::Integer(kind)))
            }
            LexemeKind::Token(TokenKind::FloatLiteral(suffix)) => {
                let span = self.bump()?.span();
                let kind = match suffix {
                    FloatLiteralSuffix::None => FloatLiteralKind::Double,
                    FloatLiteralSuffix::Float => FloatLiteralKind::Float,
                };
                self.add_expression(span, Expression::Literal(LiteralKind::Float(kind)))
            }
            LexemeKind::Token(TokenKind::CharLiteral) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::Literal(LiteralKind::Char))
            }
            LexemeKind::Token(TokenKind::Keyword(Keyword::True)) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::Literal(LiteralKind::Boolean(true)))
            }
            LexemeKind::Token(TokenKind::Keyword(Keyword::False)) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::Literal(LiteralKind::Boolean(false)))
            }
            LexemeKind::Token(TokenKind::Keyword(Keyword::Null)) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::Literal(LiteralKind::Null))
            }
            LexemeKind::Token(TokenKind::Keyword(Keyword::This)) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::This)
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => self.parse_group(stops),
            LexemeKind::Token(TokenKind::Symbol(Symbol::ColonColon)) => {
                self.parse_unbound_reference(stops)
            }
            LexemeKind::Token(TokenKind::StringStart) => self.parse_string(),
            LexemeKind::Invalid(_) | LexemeKind::Token(TokenKind::ReservedWord(_)) => {
                let span = self.bump()?.span();
                self.add_expression(span, Expression::Error)
            }
            _ => {
                let span = self.bump()?.span();
                self.emit(codes::EXPECTED_EXPRESSION, "expected expression", span)?;
                self.add_expression(span, Expression::Error)
            }
        }
    }

    pub(super) fn parse_if(
        &mut self,
        outer_stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let keyword_span = self.bump()?.span();
        let condition = self.parse_parenthesized_condition(keyword_span, outer_stops)?;
        let then_branch = self.parse_control_body(outer_stops.with(Stops::ELSE))?;
        let (else_span, else_branch) = if self.current_is_keyword(Keyword::Else)
            && !self.else_starts_when_entry(outer_stops)
            && !self.at_committed_when_arm_boundary(outer_stops)?
            && !self.unclosed_when_operand_boundary(outer_stops)?
        {
            let else_span = self.bump()?.span();
            let branch = self.parse_control_body(outer_stops)?;
            (Some(else_span), Some(branch))
        } else {
            (None, None)
        };
        let end = else_branch
            .map(|branch| self.statement_span(branch).map(Span::end))
            .transpose()?
            .unwrap_or(self.statement_span(then_branch)?.end());
        self.add_expression(
            self.span(keyword_span.start(), end)?,
            Expression::If {
                keyword_span,
                condition,
                then_branch,
                else_span,
                else_branch,
            },
        )
    }

    /// `if` 的 else 分支不能以 `->` 开头，因此 entry body 中的 `else ->` 只能是外层 `when` 的
    /// 下一臂。entry body 之外没有可接收它的 `when`，仍由 `if` 取走并报告缺分支体。
    fn else_starts_when_entry(&self, outer_stops: Stops) -> bool {
        outer_stops.when_entry_body.is_some() && self.peek_is_symbol(1, Symbol::Arrow)
    }

    pub(super) fn parse_parenthesized_condition(
        &mut self,
        keyword_span: Span,
        outer_stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        if !self.current_is_symbol(Symbol::LeftParen) {
            let current = self.current()?;
            let span = self.boundary_span(current, outer_stops)?;
            self.emit(codes::EXPECTED_CONDITION, "expected condition", span)?;
            return self.add_expression(self.empty_at(keyword_span.end())?, Expression::Error);
        }
        let opener = self.bump()?.span();
        let condition = if self.current_is_symbol(Symbol::RightParen) {
            let empty = self.empty_at(self.current()?.span().start())?;
            self.emit(codes::EXPECTED_CONDITION, "expected condition", empty)?;
            self.add_expression(empty, Expression::Error)?
        } else {
            self.parse_expression_bp(
                0,
                outer_stops
                    .without_lambda_body_soft_stops()
                    .with(Stops::RIGHT_PAREN),
            )?
        };
        if self.current_is_symbol(Symbol::RightParen) {
            self.bump()?;
        } else if !self.is_poison() {
            self.emit_closing(self.boundary_span(self.current()?, outer_stops)?, opener)?;
        }
        Ok(condition)
    }

    pub(super) fn parse_control_body(
        &mut self,
        outer_stops: Stops,
    ) -> Result<StatementId, ParserInternalError> {
        if self.at_committed_when_arm_boundary(outer_stops)?
            || self.unclosed_when_operand_boundary(outer_stops)?
        {
            let at = self.empty_at(self.current()?.span().start())?;
            self.emit(codes::EXPECTED_CONTROL_BODY, "expected control body", at)?;
            let end = self.empty_at(self.previous_significant_end())?;
            return self.add_statement(end, Statement::Error);
        }
        if self.current_is_symbol(Symbol::LeftBrace) {
            return self.parse_control_block(outer_stops);
        }
        let current = self.current()?;
        if self.can_start_expression(current) {
            let expression = self.parse_expression_bp(0, outer_stops)?;
            let span = self.expression_span(expression)?;
            if let Some(end) = self.recover_poison_before_else(outer_stops)? {
                return self.add_statement(self.span(span.start(), end)?, Statement::Error);
            }
            return self.add_statement(span, Statement::Expression { expression });
        }
        let span = self.boundary_span(current, outer_stops)?;
        if !self.is_poison() {
            self.emit(codes::EXPECTED_CONTROL_BODY, "expected control body", span)?;
        }
        self.add_statement(span, Statement::Error)
    }

    pub(super) fn parse_control_block(
        &mut self,
        outer_stops: Stops,
    ) -> Result<StatementId, ParserInternalError> {
        let opener = self.bump()?.span();
        let mut elements = Vec::new();
        while !self.current_is_symbol(Symbol::RightBrace)
            && !outer_stops.contains_hard(self.current()?)
            && !matches!(self.current()?.kind(), LexemeKind::Eof)
        {
            while self.current_is_symbol(Symbol::Semicolon) {
                self.bump()?;
            }
            if self.current_is_symbol(Symbol::RightBrace)
                || outer_stops.contains_hard(self.current()?)
                || matches!(self.current()?.kind(), LexemeKind::Eof)
            {
                break;
            }
            let before = self.index;
            let diagnostics_before = self.diagnostics.len();
            let element = self.parse_block_element(outer_stops)?;
            if self.diagnostics.len() == diagnostics_before {
                self.check_block_element_separator(element, outer_stops)?;
            }
            elements.push(element);
            if self.index <= before {
                return Err(ParserInternalError::InvalidLexemeStream);
            }
            while self.current_is_symbol(Symbol::Semicolon) {
                self.bump()?;
            }
        }
        let end = if self.current_is_symbol(Symbol::RightBrace) {
            self.bump()?.span().end()
        } else {
            let current = self.current()?;
            if !self.lexical_recoveries.terminal_error_at_eof && !self.is_poison() {
                self.emit_closing(self.empty_at(current.span().start())?, opener)?;
            }
            self.previous_significant_end().max(opener.end())
        };
        let tail_start = self.current()?.span().start();
        let end = if let Some(tail_end) = self.recover_poison_before_else(outer_stops)? {
            elements.push(self.add_statement(self.span(tail_start, tail_end)?, Statement::Error)?);
            tail_end
        } else {
            end
        };
        self.add_statement(
            self.span(opener.start(), end)?,
            Statement::ControlBody { elements },
        )
    }

    pub(super) fn parse_when(
        &mut self,
        outer_stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let keyword_span = self.bump()?.span();
        let subject = if self.current_is_symbol(Symbol::LeftParen) {
            let opener = self.bump()?.span();
            let subject = if self.current_is_symbol(Symbol::RightParen) {
                let empty = self.empty_at(self.current()?.span().start())?;
                self.emit(codes::EXPECTED_CONDITION, "expected condition", empty)?;
                self.add_expression(empty, Expression::Error)?
            } else {
                self.parse_expression_bp(0, Stops::ROOT.with(Stops::RIGHT_PAREN))?
            };
            if self.current_is_symbol(Symbol::RightParen) {
                self.bump()?;
            } else if !self.is_poison() {
                self.emit_closing(self.boundary_span(self.current()?, outer_stops)?, opener)?;
            }
            Some(subject)
        } else {
            None
        };
        if !self.current_is_symbol(Symbol::LeftBrace) {
            let current = self.current()?;
            let span = self.boundary_span(current, outer_stops)?;
            self.emit(codes::EXPECTED_CONTROL_BODY, "expected control body", span)?;
            return self.add_expression(
                self.span(keyword_span.start(), self.previous_significant_end())?,
                Expression::When {
                    keyword_span,
                    subject,
                    entries: Vec::new(),
                },
            );
        }
        let opener_raw = self.current_raw()?;
        let opener = self.bump()?.span();
        let mut entries = Vec::new();
        while !self.current_is_symbol(Symbol::RightBrace)
            && !outer_stops.contains_hard(self.current()?)
        {
            let before = self.index;
            entries.push(self.parse_when_entry(outer_stops, subject.is_some(), opener_raw)?);
            if self.index <= before {
                return Err(ParserInternalError::InvalidLexemeStream);
            }
            // A caller delimiter or EOF ends recovery without starting another arm.
            if self.current_is_symbol(Symbol::RightBrace)
                || outer_stops.contains_hard(self.current()?)
            {
                break;
            }
            if self.current_is_symbol(Symbol::Semicolon) {
                self.bump()?;
            } else if !self.gap_has_line_break(
                self.previous_significant_end(),
                self.current()?.span().start(),
            )? {
                self.emit(
                    codes::EXPECTED_WHEN_ENTRY_SEPARATOR,
                    "expected when entry separator",
                    self.current()?.span(),
                )?;
            }
        }
        let end = if self.current_is_symbol(Symbol::RightBrace) {
            self.bump()?.span().end()
        } else {
            let current = self.current()?;
            if !self.lexical_recoveries.terminal_error_at_eof && !self.is_poison() {
                self.emit_closing(self.empty_at(current.span().start())?, opener)?;
            }
            self.previous_significant_end().max(opener.end())
        };
        self.add_expression(
            self.span(keyword_span.start(), end)?,
            Expression::When {
                keyword_span,
                subject,
                entries,
            },
        )
    }

    fn parse_when_entry(
        &mut self,
        outer_stops: Stops,
        has_subject: bool,
        when_opener: usize,
    ) -> Result<WhenEntry, ParserInternalError> {
        let start = self.current()?.span().start();
        let (conditions, else_span) = if self.current_is_keyword(Keyword::Else) {
            (Vec::new(), Some(self.bump()?.span()))
        } else {
            let mut conditions = Vec::new();
            loop {
                conditions.push(self.parse_when_condition(outer_stops)?);
                if self.current_is_symbol(Symbol::Comma) {
                    self.bump()?;
                    continue;
                }
                break;
            }
            (conditions, None)
        };
        let arrow_span = if self.current_is_symbol(Symbol::Arrow) {
            self.bump()?.span()
        } else {
            let span = self.boundary_span(self.current()?, outer_stops.with(Stops::RIGHT_BRACE))?;
            self.emit(codes::EXPECTED_WHEN_ARROW, "expected when arrow", span)?;
            self.empty_at(self.previous_significant_end())?
        };
        let previous = self
            .lexical_recoveries
            .active_when_body_opener
            .replace(Some(when_opener));
        let body = self.parse_control_body(
            outer_stops
                .with(Stops::RIGHT_BRACE)
                .as_when_entry_body(has_subject),
        );
        self.lexical_recoveries
            .active_when_body_opener
            .set(previous);
        let body = body?;
        let end = self.statement_span(body)?.end().max(arrow_span.end());
        Ok(WhenEntry {
            span: self.span(start, end)?,
            conditions,
            else_span,
            arrow_span,
            body,
        })
    }

    pub(super) fn parse_when_condition(
        &mut self,
        outer_stops: Stops,
    ) -> Result<WhenCondition, ParserInternalError> {
        let condition_stops = Stops {
            when_entry_body: None,
            ..outer_stops
                .without_lambda_body_soft_stops()
                .with(Stops::COMMA)
                .with(Stops::ARROW)
                .with(Stops::RIGHT_BRACE)
        };
        let current = self.current()?;
        match when_condition_dispatch(current.kind(), self.can_start_expression(current)) {
            WhenConditionDispatch::TypeTest { negated } => {
                let operator = self.bump()?;
                let type_ref = self.parse_type_ref(TypeStops::from_expression(condition_stops))?;
                Ok(WhenCondition::TypeTest {
                    operator_span: operator.span(),
                    negated,
                    type_ref,
                })
            }
            WhenConditionDispatch::Contains { negated } => {
                let operator = self.bump()?;
                let expression = if self.can_start_expression(self.current()?) {
                    self.parse_expression_bp(0, condition_stops)?
                } else {
                    let span = self.boundary_span(self.current()?, condition_stops)?;
                    self.emit(codes::EXPECTED_CONDITION, "expected condition", span)?;
                    self.add_expression(span, Expression::Error)?
                };
                Ok(WhenCondition::Contains {
                    operator_span: operator.span(),
                    negated,
                    expression,
                })
            }
            WhenConditionDispatch::ExpectedWhenEntry => {
                let span = self.boundary_span(current, condition_stops)?;
                self.emit(codes::EXPECTED_WHEN_ENTRY, "expected when entry", span)?;
                if !condition_stops.contains(current) {
                    self.bump()?;
                }
                let expression = self.add_expression(span, Expression::Error)?;
                Ok(WhenCondition::Expression(expression))
            }
            WhenConditionDispatch::Expression => Ok(WhenCondition::Expression(
                self.parse_expression_bp(0, condition_stops)?,
            )),
        }
    }

    pub(super) fn parse_return(
        &mut self,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let keyword_span = self.bump()?.span();
        let current = self.current()?;
        let can_start = self.can_start_expression(current);
        let has_line_break =
            can_start && self.gap_has_line_break(keyword_span.end(), current.span().start())?;
        let value = if return_parses_value(
            can_start,
            has_line_break,
            stops.contains(current),
            control_expression_start_kind(current.kind()),
        ) {
            Some(self.parse_expression_bp(0, stops)?)
        } else {
            None
        };
        let end = value
            .map(|value| self.expression_span(value).map(Span::end))
            .transpose()?
            .unwrap_or(keyword_span.end());
        self.add_expression(
            self.span(keyword_span.start(), end)?,
            Expression::Return {
                keyword_span,
                value,
            },
        )
    }

    pub(super) fn parse_super(
        &mut self,
        outer_stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let keyword_span = self.bump()?.span();
        if self.is_poison() {
            let end = self.bump()?.span().end();
            return self.add_expression(self.span(keyword_span.start(), end)?, Expression::Error);
        }
        let interface = if self.current_is_symbol(Symbol::Less) {
            let opener = self.bump()?.span();
            let type_ref = self.parse_type_ref(TypeStops::empty().with(TypeStops::GREATER))?;
            if self.current_is_symbol(Symbol::Greater) {
                self.bump()?;
            } else if !self.is_poison() {
                self.emit_closing(
                    self.type_boundary_span(self.current()?, TypeStops::empty())?,
                    opener,
                )?;
            }
            type_ref
        } else {
            let span = self.boundary_span(self.current()?, outer_stops)?;
            self.emit(
                codes::EXPECTED_SUPER_INTERFACE,
                "expected super interface",
                span,
            )?;
            self.add_type_ref(span, TypeRef::Error)?
        };
        if self.is_poison() {
            let end = self.bump()?.span().end();
            return self.add_expression(self.span(keyword_span.start(), end)?, Expression::Error);
        }
        let dot_span = if self.current_is_symbol(Symbol::Dot) {
            self.bump()?.span()
        } else {
            let span = self.boundary_span(self.current()?, outer_stops)?;
            self.emit(
                codes::EXPECTED_SUPER_MEMBER_SEPARATOR,
                "expected super member separator",
                span,
            )?;
            self.empty_at(self.previous_significant_end())?
        };
        if self.is_poison() {
            let end = self.bump()?.span().end();
            return self.add_expression(self.span(keyword_span.start(), end)?, Expression::Error);
        }
        let name_span = if self.current_is_identifier() {
            self.bump()?.span()
        } else {
            let span = self.boundary_span(self.current()?, outer_stops)?;
            self.emit(
                codes::EXPECTED_MEMBER_NAME,
                "expected member or reference name",
                span,
            )?;
            self.empty_at(self.previous_significant_end())?
        };
        let end = name_span
            .end()
            .max(dot_span.end())
            .max(self.type_span(interface)?.end())
            .max(keyword_span.end());
        self.add_expression(
            self.span(keyword_span.start(), end)?,
            Expression::SuperMember {
                keyword_span,
                interface,
                dot_span,
                name_span,
            },
        )
    }

    pub(super) fn parse_group(
        &mut self,
        outer_stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let group_stops = outer_stops.without_file_and_semicolon_stops();
        let opener_raw = self.current_raw()?;
        let opener = self.bump()?.span();
        let leading_poison = self.is_poison();
        let diagnostic_count = self.diagnostics.len();
        let mut inner = self.parse_expression_bp(
            0,
            group_stops
                .without_lambda_body_soft_stops()
                .with(Stops::RIGHT_PAREN),
        )?;
        let current = self.current()?;
        let poisoned = leading_poison || self.is_poison();
        let at_right_paren = matches!(
            current.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen))
        );
        let declaration_tail = is_group_declaration_tail_kind(current.kind(), self.file_mode);
        let non_poison_action = group_non_poison_tail_action(
            at_right_paren,
            declaration_tail,
            matches!(
                current.kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
            ),
            outer_stops.contains(current),
        );
        let skipped = if poisoned {
            let preserve_block_separator =
                outer_stops.delimiters & Stops::BLOCK_STATEMENT_SEPARATOR != 0;
            if outer_stops.delimiters & Stops::ELSE != 0 && self.current_is_keyword(Keyword::Else) {
                None
            } else if let Some(end) = self.recover_poison_before_else(outer_stops)? {
                Some(end)
            } else {
                let skipped = self.skip_to_group_closer(opener_raw, preserve_block_separator)?;
                if skipped.is_none()
                    && preserve_block_separator
                    && self.is_poison()
                    && let Some((separator, end)) = self.adjacent_poison_tail_boundary()?
                    && self
                        .lexical_recoveries
                        .block_statement_follows(self.lexed, separator)
                {
                    self.index = separator;
                    Some(end)
                } else {
                    skipped
                }
            }
        } else if non_poison_action == GroupNonPoisonTailAction::TryConfirmedCloser {
            self.skip_to_confirmed_group_closer(opener_raw, outer_stops)?
        } else {
            None
        };
        if let Some(end) = skipped {
            if !poisoned && self.diagnostics.len() == diagnostic_count {
                self.emit(
                    codes::UNEXPECTED_TRAILING_TOKEN,
                    "unexpected trailing token",
                    current.span(),
                )?;
            }
            let start = self.expression_span(inner)?.start();
            inner = self.add_expression(self.span(start, end)?, Expression::Error)?;
        } else if !poisoned && non_poison_action == GroupNonPoisonTailAction::RecoverDeclarationTail
        {
            self.emit(
                codes::UNEXPECTED_TRAILING_TOKEN,
                "unexpected trailing token",
                current.span(),
            )?;
            let start = self.expression_span(inner)?.start();
            let end = self.recover_declaration_region(
                DeclarationStops::from_expression_hard(group_stops)
                    .with(DeclarationStops::RIGHT_PAREN),
            )?;
            inner = self.add_expression(self.span(start, end)?, Expression::Error)?;
        }
        let inner_span = self.expression_span(inner)?;
        let end = if self.current_is_symbol(Symbol::RightParen) {
            self.bump()?.span().end()
        } else {
            let current = self.current()?;
            if !self.is_poison() {
                let stops = if poisoned { outer_stops } else { group_stops };
                self.emit_closing(self.boundary_span(current, stops)?, opener)?;
            }
            inner_span.end().max(opener.end())
        };
        self.add_expression(
            self.span(opener.start(), end)?,
            Expression::Group { expression: inner },
        )
    }

    pub(super) fn parse_unbound_reference(
        &mut self,
        stops: Stops,
    ) -> Result<ExpressionId, ParserInternalError> {
        let operator_span = self.bump()?.span();
        if self.current_is_identifier() {
            let name_span = self.bump()?.span();
            return self.add_expression(
                self.span(operator_span.start(), name_span.end())?,
                Expression::CallableReference {
                    receiver: None,
                    operator_span,
                    name_span,
                },
            );
        }

        let current = self.current()?;
        let end = if self.is_poison() {
            self.bump()?.span().end()
        } else {
            let primary = self.boundary_span(current, stops)?;
            self.emit(
                codes::EXPECTED_MEMBER_NAME,
                "expected member or reference name",
                primary,
            )?;
            operator_span.end()
        };
        self.add_expression(self.span(operator_span.start(), end)?, Expression::Error)
    }

    pub(super) fn parse_string(&mut self) -> Result<ExpressionId, ParserInternalError> {
        let opener = self.bump()?.span();
        let mut parts = Vec::new();
        let mut end = opener.end();
        loop {
            let current = self.current()?;
            match current.kind() {
                LexemeKind::Token(TokenKind::StringText) => {
                    let span = self.bump()?.span();
                    end = span.end();
                    parts.push(StringPart::Text(span));
                }
                LexemeKind::Token(TokenKind::InterpolationStart) => {
                    let interpolation_start = self.bump()?.span();
                    let expression =
                        self.parse_expression_bp(0, Stops::ROOT.with(Stops::INTERPOLATION_END))?;
                    let expression = self.consume_expression_tail(
                        expression,
                        Stops::ROOT.with(Stops::INTERPOLATION_END),
                    )?;
                    let expression_span = self.expression_span(expression)?;
                    let interpolation_end = if matches!(
                        self.current()?.kind(),
                        LexemeKind::Token(TokenKind::InterpolationEnd)
                    ) {
                        self.bump()?.span().end()
                    } else {
                        let boundary = self.current()?.span();
                        let lexer_owns_owner_recovery = self
                            .lexical_recoveries
                            .unterminated_interpolation_starts
                            .binary_search(&interpolation_start.start())
                            .is_ok();
                        if string_missing_closer_emits_diagnostic(
                            lexer_owns_owner_recovery,
                            boundary.end() == self.lexical_recoveries.source_len,
                            self.lexical_recoveries.terminal_error_at_eof,
                        ) {
                            self.emit_closing(boundary, interpolation_start)?;
                        }
                        expression_span.end().max(interpolation_start.end())
                    };
                    let span = self.span(interpolation_start.start(), interpolation_end)?;
                    end = span.end();
                    parts.push(StringPart::Interpolation { span, expression });
                }
                LexemeKind::Token(TokenKind::StringEnd) => {
                    end = self.bump()?.span().end();
                    break;
                }
                LexemeKind::Invalid(_) => {
                    let span = self.bump()?.span();
                    end = span.end();
                    parts.push(StringPart::Error(span));
                    if self
                        .lexical_recoveries
                        .string_recovery_end(opener.start())
                        .is_some_and(|recovery_end| span.end() >= recovery_end)
                    {
                        break;
                    }
                }
                _ => {
                    let lexer_owns_owner_recovery = self
                        .lexical_recoveries
                        .string_recovery_end(opener.start())
                        .is_some();
                    if string_missing_closer_emits_diagnostic(
                        lexer_owns_owner_recovery,
                        current.span().end() == self.lexical_recoveries.source_len,
                        self.lexical_recoveries.terminal_error_at_eof,
                    ) {
                        self.emit_closing(self.boundary_span(current, Stops::ROOT)?, opener)?;
                    }
                    break;
                }
            }
        }
        self.add_expression(
            self.span(opener.start(), end)?,
            Expression::String { parts },
        )
    }
}
