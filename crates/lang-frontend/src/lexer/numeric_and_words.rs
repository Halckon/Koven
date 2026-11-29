//! Shared zero-allocation pure kernels for numeric literals, identifiers, and
//! keyword/reserved-word/symbol classification (`SPEC-0530`).

use super::{FloatLiteralSuffix, IntegerLiteralSuffix, Keyword, ReservedWord, Symbol, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DigitScanState {
    pub(super) has_digits: bool,
    pub(super) last_was_digit: bool,
    pub(super) invalid_underscore: bool,
}

impl DigitScanState {
    pub(super) const INITIAL: Self = Self {
        has_digits: false,
        last_was_digit: false,
        invalid_underscore: false,
    };

    pub(super) const fn step_digit(self) -> Self {
        Self {
            has_digits: true,
            last_was_digit: true,
            invalid_underscore: self.invalid_underscore,
        }
    }

    pub(super) const fn step_underscore(self) -> Self {
        Self {
            has_digits: self.has_digits,
            last_was_digit: false,
            invalid_underscore: self.invalid_underscore || !self.last_was_digit,
        }
    }

    pub(super) const fn finish_valid(self) -> bool {
        self.has_digits && !self.invalid_underscore && self.last_was_digit
    }
}

pub(super) const fn classify_radix_integer_suffix(
    first: Option<u8>,
    second: Option<u8>,
) -> (IntegerLiteralSuffix, usize) {
    match first {
        Some(b'L') => (IntegerLiteralSuffix::Long, 1),
        Some(b'u' | b'U') => match second {
            Some(b'L') => (IntegerLiteralSuffix::UnsignedLong, 2),
            _ => (IntegerLiteralSuffix::Unsigned, 1),
        },
        _ => (IntegerLiteralSuffix::None, 0),
    }
}

pub(super) const fn classify_decimal_numeric_kind(
    has_fraction: bool,
    first: Option<u8>,
    second: Option<u8>,
) -> (TokenKind, usize) {
    if has_fraction {
        if matches!(first, Some(b'f' | b'F')) {
            (TokenKind::FloatLiteral(FloatLiteralSuffix::Float), 1)
        } else {
            (TokenKind::FloatLiteral(FloatLiteralSuffix::None), 0)
        }
    } else if matches!(first, Some(b'f' | b'F')) {
        (TokenKind::FloatLiteral(FloatLiteralSuffix::Float), 1)
    } else {
        let (suffix, consumed) = classify_radix_integer_suffix(first, second);
        (TokenKind::IntegerLiteral(suffix), consumed)
    }
}

pub(super) const fn is_identifier_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

pub(super) const fn is_identifier_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

pub(super) const fn compound_word_boundary_allows(next_byte: Option<u8>) -> bool {
    match next_byte {
        Some(byte) => !is_identifier_continue(byte),
        None => true,
    }
}

pub(super) fn compound_word_symbol(text: &str) -> Option<(Symbol, usize)> {
    for (word, kind) in [("!in", Symbol::BangIn), ("!is", Symbol::BangIs)] {
        if text.starts_with(word)
            && compound_word_boundary_allows(text.as_bytes().get(word.len()).copied())
        {
            return Some((kind, word.len()));
        }
    }
    None
}

pub(super) const FIXED_SYMBOLS: &[(&str, Symbol)] = &[
    ("..<", Symbol::DotDotLess),
    ("?.", Symbol::QuestionDot),
    ("?:", Symbol::QuestionColon),
    ("!!", Symbol::BangBang),
    ("::", Symbol::ColonColon),
    ("->", Symbol::Arrow),
    ("..", Symbol::DotDot),
    ("<=", Symbol::LessEqual),
    (">=", Symbol::GreaterEqual),
    ("==", Symbol::EqualEqual),
    ("!=", Symbol::BangEqual),
    ("&&", Symbol::AndAnd),
    ("||", Symbol::OrOr),
    ("+=", Symbol::PlusEqual),
    ("-=", Symbol::MinusEqual),
    ("*=", Symbol::StarEqual),
    ("/=", Symbol::SlashEqual),
    ("%=", Symbol::PercentEqual),
    ("(", Symbol::LeftParen),
    (")", Symbol::RightParen),
    ("[", Symbol::LeftBracket),
    ("]", Symbol::RightBracket),
    ("{", Symbol::LeftBrace),
    ("}", Symbol::RightBrace),
    (",", Symbol::Comma),
    (":", Symbol::Colon),
    (";", Symbol::Semicolon),
    ("@", Symbol::At),
    (".", Symbol::Dot),
    ("?", Symbol::Question),
    ("!", Symbol::Bang),
    ("*", Symbol::Star),
    ("/", Symbol::Slash),
    ("%", Symbol::Percent),
    ("+", Symbol::Plus),
    ("-", Symbol::Minus),
    ("<", Symbol::Less),
    (">", Symbol::Greater),
    ("&", Symbol::Ampersand),
    ("=", Symbol::Equal),
];

pub(super) fn fixed_symbol(text: &str) -> Option<(Symbol, usize)> {
    FIXED_SYMBOLS
        .iter()
        .find(|(spelling, _)| text.starts_with(spelling))
        .map(|(spelling, kind)| (*kind, spelling.len()))
}

pub(super) fn keyword(word: &str) -> Option<Keyword> {
    Some(match word {
        "class" => Keyword::Class,
        "companion" => Keyword::Companion,
        "const" => Keyword::Const,
        "enum" => Keyword::Enum,
        "extern" => Keyword::Extern,
        "fun" => Keyword::Fun,
        "import" => Keyword::Import,
        "interface" => Keyword::Interface,
        "object" => Keyword::Object,
        "package" => Keyword::Package,
        "typealias" => Keyword::Typealias,
        "val" => Keyword::Val,
        "var" => Keyword::Var,
        "vararg" => Keyword::Vararg,
        "break" => Keyword::Break,
        "continue" => Keyword::Continue,
        "else" => Keyword::Else,
        "for" => Keyword::For,
        "if" => Keyword::If,
        "in" => Keyword::In,
        "is" => Keyword::Is,
        "return" => Keyword::Return,
        "when" => Keyword::When,
        "while" => Keyword::While,
        "unsafe" => Keyword::Unsafe,
        "internal" => Keyword::Internal,
        "private" => Keyword::Private,
        "public" => Keyword::Public,
        "as" => Keyword::As,
        "false" => Keyword::False,
        "null" => Keyword::Null,
        "operator" => Keyword::Operator,
        "override" => Keyword::Override,
        "super" => Keyword::Super,
        "this" => Keyword::This,
        "true" => Keyword::True,
        _ => return None,
    })
}

pub(super) fn reserved_word(word: &str) -> Option<ReservedWord> {
    Some(match word {
        "async" => ReservedWord::Async,
        "await" => ReservedWord::Await,
        "suspend" => ReservedWord::Suspend,
        "actor" => ReservedWord::Actor,
        "spawn" => ReservedWord::Spawn,
        "sealed" => ReservedWord::Sealed,
        "dyn" => ReservedWord::Dyn,
        "where" => ReservedWord::Where,
        "yield" => ReservedWord::Yield,
        "macro" => ReservedWord::Macro,
        "reify" => ReservedWord::Reify,
        _ => return None,
    })
}
