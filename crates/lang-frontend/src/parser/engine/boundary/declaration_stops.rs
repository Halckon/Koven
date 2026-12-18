use super::*;

#[derive(Clone, Copy)]
pub(in crate::parser::engine) struct DeclarationStops(pub(in crate::parser::engine) u32);

impl DeclarationStops {
    pub(in crate::parser::engine) const EMPTY: Self = Self(0);
    pub(in crate::parser::engine) const COMMA: u32 = 1 << 0;
    pub(in crate::parser::engine) const RIGHT_PAREN: u32 = 1 << 1;
    pub(in crate::parser::engine) const GREATER: u32 = 1 << 2;
    pub(in crate::parser::engine) const LEFT_BRACE: u32 = 1 << 3;
    pub(in crate::parser::engine) const COLON: u32 = 1 << 4;
    pub(in crate::parser::engine) const EQUAL: u32 = 1 << 5;
    pub(in crate::parser::engine) const LEFT_PAREN: u32 = 1 << 6;
    pub(in crate::parser::engine) const RIGHT_BRACE: u32 = 1 << 7;
    pub(in crate::parser::engine) const BLOCK_ELEMENT: u32 = 1 << 8;
    pub(in crate::parser::engine) const RIGHT_BRACKET: u32 = 1 << 9;
    pub(in crate::parser::engine) const INTERPOLATION_END: u32 = 1 << 10;
    pub(in crate::parser::engine) const FILE: Self = Self(1 << 11);
    pub(in crate::parser::engine) const SEMICOLON: u32 = 1 << 12;
    pub(in crate::parser::engine) const CLASS_MEMBER: u32 = 1 << 13;
    pub(in crate::parser::engine) const ENUM_VARIANT: u32 = 1 << 14;
    pub(in crate::parser::engine) const ARROW: u32 = 1 << 15;
    const ELSE: u32 = 1 << 16;
    const CONTROL_EXPRESSION: u32 = 1 << 17;
    pub(in crate::parser::engine) const CLASS_BODY: u32 = 1 << 18;
    pub(in crate::parser::engine) const CLASS_FILE: u32 = 1 << 19;
    pub(in crate::parser::engine) const SUPERTYPE_SUFFIX: u32 = 1 << 20;
    pub(super) const TYPE_ELEMENT: u32 = 1 << 21;
    pub(in crate::parser::engine) const LEADING_UNPROVED_ANGLE_COMMA: u32 = 1 << 22;
    pub(in crate::parser::engine) const DELEGATION_ERROR_TARGET: u32 = 1 << 23;
    pub(in crate::parser::engine) const DELEGATION_UNSUPPORTED_SUFFIX: u32 = 1 << 24;
    pub(in crate::parser::engine) const PROVEN_GROUPS: u32 = 1 << 25;
    pub(in crate::parser::engine) const BLOCK_STATEMENT_SEPARATOR: u32 = 1 << 26;

    pub(in crate::parser::engine) const fn has_block_statement_separator(self) -> bool {
        self.0 & Self::BLOCK_STATEMENT_SEPARATOR != 0
    }

    pub(in crate::parser::engine) const fn requires_proven_groups(self) -> bool {
        self.0 & Self::PROVEN_GROUPS != 0
    }

    pub(in crate::parser::engine) const fn in_delegation_recovery(self) -> bool {
        self.0 & (Self::DELEGATION_ERROR_TARGET | Self::DELEGATION_UNSUPPORTED_SUFFIX) != 0
    }

    pub(in crate::parser::engine) const fn in_unsupported_delegation_suffix(self) -> bool {
        self.0 & Self::DELEGATION_UNSUPPORTED_SUFFIX != 0
    }

    pub(in crate::parser::engine) const fn keeps_unproved_angle_comma(self, leading: bool) -> bool {
        self.in_delegation_recovery()
            || (leading && self.0 & Self::LEADING_UNPROVED_ANGLE_COMMA != 0)
    }

    pub(in crate::parser::engine) const fn recovers_type_element(self) -> bool {
        self.0 & Self::TYPE_ELEMENT != 0
    }

    pub(in crate::parser::engine) const fn has_semicolon(self) -> bool {
        self.0 & Self::SEMICOLON != 0
    }

    pub(in crate::parser::engine) const fn has_supertype_suffix(self) -> bool {
        self.0 & Self::SUPERTYPE_SUFFIX != 0
    }

    pub(in crate::parser::engine) const fn has_greater(self) -> bool {
        self.0 & Self::GREATER != 0
    }

    pub(in crate::parser::engine) const fn has_class_file_boundary(self) -> bool {
        self.0 & Self::CLASS_FILE != 0
    }

    pub(in crate::parser::engine) const fn from_expression_hard(stops: Stops) -> Self {
        let mut bits = 0;
        if stops.delimiters & Stops::RIGHT_PAREN != 0 {
            bits |= Self::RIGHT_PAREN;
        }
        if stops.delimiters & Stops::RIGHT_BRACKET != 0 {
            bits |= Self::RIGHT_BRACKET;
        }
        if stops.delimiters & Stops::RIGHT_BRACE != 0 {
            bits |= Self::RIGHT_BRACE;
        }
        if stops.delimiters & Stops::INTERPOLATION_END != 0 {
            bits |= Self::INTERPOLATION_END;
        }
        if stops.delimiters & Stops::BLOCK_STATEMENT_SEPARATOR != 0 {
            bits |= Self::BLOCK_STATEMENT_SEPARATOR;
        }
        Self(bits)
    }

    pub(in crate::parser::engine) const fn from_expression(stops: Stops) -> Self {
        let mut result = Self::from_expression_hard(stops);
        if stops.delimiters & (Stops::COMMA | Stops::LAMBDA_COMMA) != 0 {
            result.0 |= Self::COMMA;
        }
        if stops.delimiters & Stops::ARROW != 0 {
            result.0 |= Self::ARROW;
        }
        if stops.delimiters & Stops::ELSE != 0 {
            result.0 |= Self::ELSE;
        }
        if stops.delimiters & Stops::FILE_DECLARATION != 0 {
            result.0 |= Self::FILE.0;
        }
        if stops.delimiters & Stops::SEMICOLON != 0 {
            result.0 |= Self::SEMICOLON;
        }
        if stops.block_elements {
            result.0 |= Self::LEFT_BRACE | Self::BLOCK_ELEMENT | Self::CONTROL_EXPRESSION;
        }
        result
    }

    pub(in crate::parser::engine) const fn with(self, flag: u32) -> Self {
        Self(self.0 | flag)
    }

    pub(in crate::parser::engine) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub(in crate::parser::engine) fn contains_hard(
        self,
        lexeme: Lexeme,
        symbol: Option<Symbol>,
    ) -> bool {
        self.contains_hard_kind(lexeme.kind(), symbol)
    }

    pub(in crate::parser::engine) fn contains_hard_kind(
        self,
        kind: LexemeKind,
        symbol: Option<Symbol>,
    ) -> bool {
        let sym_hit = match symbol {
            Some(Symbol::RightParen) => self.0 & Self::RIGHT_PAREN != 0,
            Some(Symbol::Greater) => self.0 & Self::GREATER != 0,
            Some(Symbol::LeftBrace) => self.0 & Self::LEFT_BRACE != 0,
            Some(Symbol::RightBrace) => self.0 & Self::RIGHT_BRACE != 0,
            Some(Symbol::RightBracket) => self.0 & Self::RIGHT_BRACKET != 0,
            _ => false,
        };
        sym_hit
            || (self.0 & Self::BLOCK_ELEMENT != 0
                && (matches!(
                    kind,
                    LexemeKind::Token(TokenKind::Keyword(Keyword::Val | Keyword::Var))
                ) || unsupported_block_element_kind(kind)))
            || (self.0 & Self::INTERPOLATION_END != 0
                && matches!(kind, LexemeKind::Token(TokenKind::InterpolationEnd)))
    }

    pub(in crate::parser::engine) fn contains_soft(
        self,
        lexeme: Lexeme,
        symbol: Option<Symbol>,
    ) -> bool {
        self.contains_soft_kind(lexeme.kind(), symbol)
    }

    pub(in crate::parser::engine) fn contains_soft_kind(
        self,
        kind: LexemeKind,
        symbol: Option<Symbol>,
    ) -> bool {
        let sym_hit = match symbol {
            Some(Symbol::Comma) => self.0 & Self::COMMA != 0,
            Some(Symbol::LeftBrace) => self.0 & Self::CLASS_BODY != 0,
            Some(Symbol::Colon) => self.0 & Self::COLON != 0,
            Some(Symbol::Equal) => self.0 & Self::EQUAL != 0,
            Some(Symbol::LeftParen) => self.0 & Self::LEFT_PAREN != 0,
            Some(Symbol::Semicolon) => self.0 & (Self::FILE.0 | Self::SEMICOLON) != 0,
            Some(Symbol::Arrow) => self.0 & Self::ARROW != 0,
            _ => false,
        };
        sym_hit
            || (self.0 & Self::ELSE != 0
                && matches!(kind, LexemeKind::Token(TokenKind::Keyword(Keyword::Else))))
            || (self.0 & Self::ENUM_VARIANT != 0
                && matches!(kind, LexemeKind::Token(TokenKind::Identifier)))
            || (self.0 & Self::CONTROL_EXPRESSION != 0 && control_expression_start_kind(kind))
            || (self.0 & Self::FILE.0 != 0 && file_construct_start_kind(kind))
    }

    pub(in crate::parser::engine) const fn stops_at_class_member(self) -> bool {
        self.0 & Self::CLASS_MEMBER != 0
    }
}
