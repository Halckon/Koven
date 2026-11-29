use super::compound::{
    GroupSelectorTokenAction, GroupedSelectorFollowerAction, compound_scan_arrow_boundary,
    compound_scan_publish_entry, compound_scan_should_pop_on_leave_then, group_selector_index_step,
    group_selector_opener_always_valid, group_selector_token_action,
    grouped_selector_follower_action, is_separated_group_opener,
};
use crate::lexer::{
    FloatLiteralSuffix, IntegerLiteralSuffix, InvalidKind, Keyword, LexemeKind, ReservedWord,
    Symbol, TokenKind, TriviaKind,
};

macro_rules! define_exhaustive_unit_enum_any {
    ($fn_name:ident, $enum_ty:ty, [$($variant:ident),+ $(,)?]) => {
        fn $fn_name() -> $enum_ty {
            #[deny(unreachable_patterns)]
            const fn assert_exhaustive(value: $enum_ty) {
                match value {
                    $(<$enum_ty>::$variant => {},)+
                }
            }

            const ALL: &[$enum_ty] = &[$(<$enum_ty>::$variant),+];
            let idx: usize = kani::any();
            kani::assume(idx < ALL.len());
            let picked = ALL[idx];
            assert_exhaustive(picked);
            picked
        }
    };
}

define_exhaustive_unit_enum_any!(
    any_integer_literal_suffix,
    IntegerLiteralSuffix,
    [None, Long, Unsigned, UnsignedLong]
);

define_exhaustive_unit_enum_any!(any_float_literal_suffix, FloatLiteralSuffix, [None, Float]);

define_exhaustive_unit_enum_any!(
    any_keyword,
    Keyword,
    [
        Class, Companion, Const, Enum, Extern, Fun, Import, Interface, Object, Package, Typealias,
        Val, Var, Vararg, Break, Continue, Else, For, If, In, Is, Return, When, While, Unsafe,
        Internal, Private, Public, As, False, Null, Operator, Override, Super, This, True,
    ]
);

define_exhaustive_unit_enum_any!(
    any_reserved_word,
    ReservedWord,
    [
        Async, Await, Suspend, Actor, Spawn, Sealed, Dyn, Where, Yield, Macro, Reify,
    ]
);

define_exhaustive_unit_enum_any!(
    any_symbol,
    Symbol,
    [
        LeftParen,
        RightParen,
        LeftBracket,
        RightBracket,
        LeftBrace,
        RightBrace,
        Comma,
        Colon,
        Semicolon,
        At,
        Dot,
        QuestionDot,
        Question,
        QuestionColon,
        BangBang,
        Bang,
        ColonColon,
        Arrow,
        Star,
        Slash,
        Percent,
        Plus,
        Minus,
        DotDot,
        DotDotLess,
        Less,
        Greater,
        LessEqual,
        GreaterEqual,
        EqualEqual,
        BangEqual,
        Ampersand,
        AndAnd,
        OrOr,
        PlusEqual,
        MinusEqual,
        StarEqual,
        SlashEqual,
        PercentEqual,
        Equal,
        AsQuestion,
        BangIn,
        BangIs,
    ]
);

define_exhaustive_unit_enum_any!(
    any_trivia_kind,
    TriviaKind,
    [Whitespace, Newline, LineComment, BlockComment]
);

define_exhaustive_unit_enum_any!(
    any_invalid_kind,
    InvalidKind,
    [
        UnexpectedCharacter,
        UnterminatedBlockComment,
        InvalidStringEscape,
        InvalidCharLiteral,
        InvalidNumericLiteral,
    ]
);

macro_rules! define_exhaustive_enum_any {
    (
        $fn_name:ident,
        $enum_ty:ty,
        [$($pat:pat => $ctor:expr),+ $(,)?]
    ) => {
        fn $fn_name() -> $enum_ty {
            #[deny(unreachable_patterns)]
            const fn assert_exhaustive(value: $enum_ty) {
                match value {
                    $($pat => {},)+
                }
            }

            const COUNT: usize = 0usize $(+ {
                let _ = stringify!($pat);
                1usize
            })+;
            let tag: usize = kani::any();
            kani::assume(tag < COUNT);

            let mut cursor = 0usize;
            $(
                if tag == cursor {
                    let picked = $ctor;
                    assert_exhaustive(picked);
                    return picked;
                }
                cursor += 1;
            )+
            unreachable!()
        }
    };
}

define_exhaustive_enum_any!(
    any_token_kind,
    TokenKind,
    [
        TokenKind::Identifier => TokenKind::Identifier,
        TokenKind::IntegerLiteral(_) => TokenKind::IntegerLiteral(any_integer_literal_suffix()),
        TokenKind::FloatLiteral(_) => TokenKind::FloatLiteral(any_float_literal_suffix()),
        TokenKind::CharLiteral => TokenKind::CharLiteral,
        TokenKind::StringStart => TokenKind::StringStart,
        TokenKind::StringText => TokenKind::StringText,
        TokenKind::InterpolationStart => TokenKind::InterpolationStart,
        TokenKind::InterpolationEnd => TokenKind::InterpolationEnd,
        TokenKind::StringEnd => TokenKind::StringEnd,
        TokenKind::Keyword(_) => TokenKind::Keyword(any_keyword()),
        TokenKind::ReservedWord(_) => TokenKind::ReservedWord(any_reserved_word()),
        TokenKind::Symbol(_) => TokenKind::Symbol(any_symbol()),
    ]
);

define_exhaustive_enum_any!(
    any_lexeme_kind,
    LexemeKind,
    [
        LexemeKind::Token(_) => LexemeKind::Token(any_token_kind()),
        LexemeKind::Trivia(_) => LexemeKind::Trivia(any_trivia_kind()),
        LexemeKind::Invalid(_) => LexemeKind::Invalid(any_invalid_kind()),
        LexemeKind::Eof => LexemeKind::Eof,
    ]
);

#[kani::proof]
#[kani::unwind(8)]
fn verify_compound_scan_invariants_len_6() {
    let first: usize = kani::any();
    let mut pending = [(0usize, 0usize); 7];
    pending[0] = (first, 0);
    let mut pending_len = 1usize;
    let mut rejected = [0usize; 7];
    let mut rejected_len = 0usize;
    let mut boundary: Option<usize> = None;
    let mut collect = true;
    let mut add_count = 0usize;

    let steps: usize = kani::any();
    kani::assume(steps <= 6);

    let mut step = 0usize;
    while step < steps {
        let op: u8 = kani::any();
        kani::assume(op < 4);
        match op {
            0 => {
                // add_candidate(raw, else_depth)
                let raw: usize = kani::any();
                let else_depth: usize = kani::any();
                pending[pending_len] = (raw, else_depth);
                pending_len += 1;
                add_count += 1;
            }
            1 => {
                // leave_then(else_depth)
                let else_depth: usize = kani::any();
                let before_pending = pending_len;
                let before_rejected = rejected_len;
                if else_depth > 0 {
                    while pending_len > 0
                        && compound_scan_should_pop_on_leave_then(
                            else_depth,
                            pending[pending_len - 1].1,
                        )
                    {
                        pending_len -= 1;
                        rejected[rejected_len] = pending[pending_len].0;
                        rejected_len += 1;
                    }
                    assert!(pending[pending_len - 1].1 < else_depth);
                } else {
                    assert!(!compound_scan_should_pop_on_leave_then(
                        else_depth,
                        pending[pending_len - 1].1
                    ));
                    assert_eq!(pending_len, before_pending);
                    assert_eq!(rejected_len, before_rejected);
                }
            }
            2 => {
                // leave_body_expression
                collect = false;
            }
            _ => {
                // reach_arrow(else_depth)
                let else_depth: usize = kani::any();
                let last = if pending_len > 0 {
                    Some(pending[pending_len - 1])
                } else {
                    None
                };
                boundary = compound_scan_arrow_boundary(last, else_depth);
                match last {
                    Some((raw, depth)) if depth == else_depth => {
                        assert_eq!(boundary, Some(raw));
                        assert!(compound_scan_publish_entry(boundary, raw));
                    }
                    _ => {
                        assert_eq!(boundary, None);
                    }
                }
            }
        }

        // Bottom entry (first, 0) is always preserved and total count is conserved.
        assert!(pending_len >= 1);
        assert_eq!(pending[0], (first, 0));
        assert_eq!(pending_len + rejected_len, 1 + add_count);
        if !collect {
            assert!(!collect);
        }

        step += 1;
    }

    let publish_first = compound_scan_publish_entry(boundary, first);
    assert_eq!(publish_first, boundary == Some(first));
}

#[kani::proof]
fn verify_separated_group_opener_and_follower_action_exhaustive() {
    let token = any_token_kind();
    let expected_opener = matches!(
        token,
        TokenKind::Symbol(Symbol::LeftParen | Symbol::LeftBrace)
    );
    assert_eq!(is_separated_group_opener(token), expected_opener);

    let kind = any_lexeme_kind();
    let expected_follower = match kind {
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => {
            GroupedSelectorFollowerAction::CheckSameLine
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::Comma)) => {
            GroupedSelectorFollowerAction::Continue
        }
        _ => GroupedSelectorFollowerAction::CheckPostfixOrInfix,
    };
    assert_eq!(grouped_selector_follower_action(kind), expected_follower);

    let expected_always_valid = matches!(
        kind,
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace))
    );
    assert_eq!(
        group_selector_opener_always_valid(kind),
        expected_always_valid
    );
}

#[kani::proof]
fn verify_group_selector_index_step_and_token_action_exhaustive() {
    let index: usize = kani::any();
    let closer: usize = kani::any();
    let nonempty: bool = kani::any();
    let step = group_selector_index_step(index, closer, nonempty);
    if index == closer {
        assert_eq!(step, Some(nonempty));
    } else if index > closer {
        assert_eq!(step, Some(false));
    } else {
        assert_eq!(step, None);
    }

    let kind = any_lexeme_kind();
    let expected_action = match kind {
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::Comma | Symbol::Semicolon | Symbol::Arrow | Symbol::Ampersand,
        )) => GroupSelectorTokenAction::Reject,
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::LeftParen | Symbol::LeftBracket | Symbol::LeftBrace,
        )) => GroupSelectorTokenAction::SkipGroup,
        LexemeKind::Token(TokenKind::Keyword(Keyword::Super)) => {
            GroupSelectorTokenAction::SkipSuperMember
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => {
            GroupSelectorTokenAction::CheckTypedCall
        }
        LexemeKind::Token(TokenKind::StringStart) => GroupSelectorTokenAction::SkipString,
        _ => GroupSelectorTokenAction::CheckCastOrTypeTest,
    };
    let actual_action = group_selector_token_action(kind);
    assert_eq!(actual_action, expected_action);

    if let LexemeKind::Token(tok) = kind
        && is_separated_group_opener(tok)
    {
        assert_eq!(actual_action, GroupSelectorTokenAction::SkipGroup);
    }
}
