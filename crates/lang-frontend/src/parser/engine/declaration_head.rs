//! 具名函数头部；扩展 receiver 复用正式 TypeRef，不创建第二套类型语法。
use super::*;

#[inline]
pub(super) const fn is_extension_receiver_follow_kind(kind: LexemeKind) -> bool {
    matches!(
        kind,
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::Dot | Symbol::Less | Symbol::Question
        ))
    )
}

#[inline]
pub(super) const fn is_extension_receiver_head_kind(
    current_is_identifier: bool,
    next1: Option<LexemeKind>,
) -> bool {
    current_is_identifier
        && match next1 {
            Some(kind) => is_extension_receiver_follow_kind(kind),
            None => false,
        }
}

impl Parser<'_> {
    pub(super) fn parse_function_head(
        &mut self,
        stops: Stops,
    ) -> Result<(NameMarker, Option<ExtensionReceiverSyntax>), ParserInternalError> {
        let current_is_identifier = self.current_is_identifier();
        let next1 = if current_is_identifier {
            self.peek(1).map(Lexeme::kind)
        } else {
            None
        };
        let extension = is_extension_receiver_head_kind(current_is_identifier, next1);
        if !extension {
            let name = self.parse_name_marker(
                codes::EXPECTED_DECLARATION_NAME,
                "expected declaration name",
                NameContext::Declaration,
            )?;
            return Ok((name, None));
        }
        let type_ref = self.parse_type_ref(
            TypeStops::from_expression(stops)
                .with(TypeStops::RIGHT_PAREN)
                .with(TypeStops::EXTENSION_NAME),
        )?;
        let dot_span = if self.current_is_symbol(Symbol::Dot) {
            self.bump()?.span()
        } else {
            let span = self.empty_at(self.current()?.span().start())?;
            self.emit(
                codes::EXPECTED_DECLARATION_NAME,
                "expected '.' before extension function name",
                span,
            )?;
            span
        };
        let name = self.parse_name_marker(
            codes::EXPECTED_DECLARATION_NAME,
            "expected extension function name",
            NameContext::Declaration,
        )?;
        Ok((
            name,
            Some(ExtensionReceiverSyntax {
                type_ref,
                dot_span,
                is_property: false,
            }),
        ))
    }

    /// 顶层 `val` 之后的有限前瞻：只匹配 `<` 或 `Ident ( <balanced> )? ( ? )? .`，
    /// 绝不误触发 `val x < 3`、`val Int?.x` 等既有诊断基线。
    pub(super) fn is_extension_property_after_val(&self) -> bool {
        let Some(first) = self.peek(0) else {
            return false;
        };
        if matches!(
            first.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::Less))
        ) {
            return true;
        }
        if !matches!(first.kind(), LexemeKind::Token(TokenKind::Identifier)) {
            return false;
        }
        let mut cursor = 1usize;
        if self.peek(cursor).is_some_and(|tok| {
            matches!(
                tok.kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Less))
            )
        }) {
            let mut depth = 0usize;
            loop {
                let Some(tok) = self.peek(cursor) else {
                    return false;
                };
                match tok.kind() {
                    LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => {
                        depth += 1;
                    }
                    LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
                        depth -= 1;
                        if depth == 0 {
                            cursor += 1;
                            break;
                        }
                    }
                    LexemeKind::Eof
                    | LexemeKind::Token(TokenKind::Symbol(
                        Symbol::Semicolon | Symbol::Equal | Symbol::LeftBrace | Symbol::RightBrace,
                    )) => return false,
                    _ => {}
                }
                cursor += 1;
            }
        }
        if self.peek(cursor).is_some_and(|tok| {
            matches!(
                tok.kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Question))
            )
        }) {
            cursor += 1;
        }
        self.peek(cursor).is_some_and(|tok| {
            matches!(
                tok.kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Dot))
            )
        })
    }

    /// 解析顶层扩展属性 `val [type_params] R.name: T get() = e`。
    pub(super) fn parse_extension_property_declaration(
        &mut self,
        val_span: Span,
        declaration_stops: Stops,
    ) -> Result<ItemId, ParserInternalError> {
        let (type_parameters, type_parameter_list_span) =
            self.parse_type_parameters(TypeParameterOwner::Function)?;
        let receiver_type_ref = self.parse_type_ref(
            TypeStops::from_expression(declaration_stops)
                .with(TypeStops::EQUAL)
                .with_extension_property_name(),
        )?;
        let dot_span = if self.current_is_symbol(Symbol::Dot) {
            self.bump()?.span()
        } else {
            let span = self.empty_at(self.current()?.span().start())?;
            self.emit(
                codes::EXPECTED_DECLARATION_NAME,
                "expected '.' before extension property name",
                span,
            )?;
            span
        };
        let name = self.parse_name_marker(
            codes::EXPECTED_DECLARATION_NAME,
            "expected extension property name",
            NameContext::Declaration,
        )?;
        let (colon_span, return_type) = if self.current_is_symbol(Symbol::Colon) {
            let colon = self.bump()?.span();
            let type_ref = self.parse_type_ref(
                TypeStops::from_expression(declaration_stops)
                    .with(TypeStops::EQUAL)
                    .with(TypeStops::LEFT_BRACE),
            )?;
            (colon, type_ref)
        } else {
            let current = self.current()?;
            let insertion = self.empty_at(current.span().start())?;
            let primary = if declaration_stops.contains(current)
                || self.current_is_symbol(Symbol::Equal)
                || matches!(current.kind(), LexemeKind::Eof)
            {
                insertion
            } else {
                current.span()
            };
            if !self.is_poison_kind(current.kind()) {
                self.emit(
                    codes::EXPECTED_RETURN_TYPE,
                    "expected explicit return type",
                    primary,
                )?;
            }
            (insertion, self.add_type_ref(insertion, TypeRef::Error)?)
        };

        // `;` 阻断 `get()` 跨行续接，不消费 `;`，交还外层分隔符处理。
        if self.current_is_symbol(Symbol::Semicolon) {
            let current = self.current()?;
            let span = current.span();
            self.emit(
                codes::EXPECTED_INITIALIZER,
                "expected 'get()' for extension property",
                span,
            )?;
            let insertion = self.empty_at(span.start())?;
            let expr = self.add_expression(insertion, Expression::Error)?;
            let end = self.previous_significant_end().max(val_span.end());
            return self.add_item(
                self.span(val_span.start(), end)?,
                Item::Function {
                    name,
                    extension_receiver: Some(ExtensionReceiverSyntax {
                        type_ref: receiver_type_ref,
                        dot_span,
                        is_property: true,
                    }),
                    type_parameters,
                    type_parameter_list_span,
                    parameters: Vec::new(),
                    form: FunctionForm::Explicit {
                        colon_span,
                        type_ref: return_type,
                        result_source: None,
                        body: FunctionBody::Expression {
                            equals_span: insertion,
                            expression: expr,
                        },
                    },
                },
            );
        }

        // 上下文 `get()`：`get` 与 `(` 必须在同一行，中间不允许换行符。
        let has_same_line_get = self.current_identifier_is("get")?
            && self.peek_is_symbol(1, Symbol::LeftParen)
            && !self.gap_has_line_break(
                self.current()?.span().end(),
                self.peek(1)
                    .ok_or(ParserInternalError::InvalidLexemeStream)?
                    .span()
                    .start(),
            )?;
        if has_same_line_get {
            let _get_span = self.bump()?.span();
            let opener = self.bump()?.span();
            if self.current_is_symbol(Symbol::RightParen) {
                self.bump()?;
            } else {
                let current = self.current()?;
                let span = self.empty_at(current.span().start())?;
                if !self.is_poison_kind(current.kind()) {
                    self.emit_closing(span, opener)?;
                }
                self.recover_declaration_region(
                    DeclarationStops::EMPTY
                        .with(DeclarationStops::RIGHT_PAREN)
                        .with(DeclarationStops::EQUAL)
                        .with(DeclarationStops::LEFT_BRACE)
                        .with(DeclarationStops::SEMICOLON),
                )?;
                if self.current_is_symbol(Symbol::RightParen) {
                    self.bump()?;
                }
            }
        } else {
            let current = self.current()?;
            let boundary =
                declaration_stops.contains(current) || matches!(current.kind(), LexemeKind::Eof);
            let primary = if boundary {
                self.empty_at(current.span().start())?
            } else {
                current.span()
            };
            if !self.is_poison_kind(current.kind()) {
                self.emit(
                    codes::EXPECTED_INITIALIZER,
                    "expected 'get()' for extension property",
                    primary,
                )?;
            }
            // 若是 `get\n()`，定向消费 `get` 及紧随的 `(...)` 以避免残留尾 token 误报。
            if self.current_identifier_is("get")? && self.peek_is_symbol(1, Symbol::LeftParen) {
                self.bump()?;
                self.bump()?;
                if self.current_is_symbol(Symbol::RightParen) {
                    self.bump()?;
                }
            } else if !boundary
                && !self.current_is_symbol(Symbol::Equal)
                && !self.current_is_symbol(Symbol::LeftBrace)
            {
                let insertion = self.empty_at(current.span().start())?;
                let expr = self.add_expression(insertion, Expression::Error)?;
                let end = self.previous_significant_end().max(val_span.end());
                return self.add_item(
                    self.span(val_span.start(), end)?,
                    Item::Function {
                        name,
                        extension_receiver: Some(ExtensionReceiverSyntax {
                            type_ref: receiver_type_ref,
                            dot_span,
                            is_property: true,
                        }),
                        type_parameters,
                        type_parameter_list_span,
                        parameters: Vec::new(),
                        form: FunctionForm::Explicit {
                            colon_span,
                            type_ref: return_type,
                            result_source: None,
                            body: FunctionBody::Expression {
                                equals_span: insertion,
                                expression: expr,
                            },
                        },
                    },
                );
            }
        }

        let (equals_span, expression) = if self.current_is_symbol(Symbol::Equal) {
            let equals = self.bump()?.span();
            let expr = self.parse_expression_bp(0, declaration_stops)?;
            (equals, expr)
        } else if self.current_is_symbol(Symbol::LeftBrace) {
            let brace = self.current()?.span();
            self.emit(
                codes::EXPECTED_INITIALIZER,
                "extension property getter requires '= expression'",
                brace,
            )?;
            let block = self.parse_block_statement(Stops::ROOT)?;
            let block_span = self.statement_span(block)?;
            let insertion = self.empty_at(brace.start())?;
            (
                insertion,
                self.add_expression(block_span, Expression::Error)?,
            )
        } else {
            let current = self.current()?;
            let boundary =
                declaration_stops.contains(current) || matches!(current.kind(), LexemeKind::Eof);
            let primary = if boundary {
                self.empty_at(current.span().start())?
            } else {
                current.span()
            };
            if !self.is_poison_kind(current.kind()) {
                self.emit(
                    codes::EXPECTED_INITIALIZER,
                    "extension property getter requires '= expression'",
                    primary,
                )?;
            }
            let insertion = self.empty_at(current.span().start())?;
            (
                insertion,
                self.add_expression(insertion, Expression::Error)?,
            )
        };
        let end = self
            .expression_span(expression)?
            .end()
            .max(self.previous_significant_end())
            .max(val_span.end());
        self.add_item(
            self.span(val_span.start(), end)?,
            Item::Function {
                name,
                extension_receiver: Some(ExtensionReceiverSyntax {
                    type_ref: receiver_type_ref,
                    dot_span,
                    is_property: true,
                }),
                type_parameters,
                type_parameter_list_span,
                parameters: Vec::new(),
                form: FunctionForm::Explicit {
                    colon_span,
                    type_ref: return_type,
                    result_source: None,
                    body: FunctionBody::Expression {
                        equals_span,
                        expression,
                    },
                },
            },
        )
    }
}
