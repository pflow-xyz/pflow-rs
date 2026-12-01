//! Guard expression lexer, ported from go-pflow's `tokenmodel/guard/lexer.go`.
//!
//! Byte-oriented like the Go original: a guard is ASCII in practice, and a
//! non-ASCII byte lexes as [`TokenType::Illegal`] rather than ending the
//! stream. That matches Go for every byte except the Latin-1 letters Go's
//! `unicode.IsLetter(rune(byte))` accepts (0xAA, 0xB5, 0xBA, 0xC0-0xFF); a
//! UTF-8 identifier is not something either side's grammar promises.

/// The kind of a lexer token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenType {
    Eof,
    Identifier,
    Number,
    /// `"..."` or `'...'`
    String,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    Comma,
    Gte,
    Lte,
    Gt,
    Lt,
    Eq,
    Neq,
    And,
    Or,
    Not,
    True,
    False,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    LBrace,
    RBrace,
    Colon,
    Assign,
    /// A byte (or unterminated string) the grammar has no meaning for. It is
    /// deliberately not [`TokenType::Eof`]: an illegal byte that ended the
    /// stream would let the parser accept the prefix before it and silently
    /// drop the rest of the guard (`a > 0 & b > 0` enforced as `a > 0`).
    Illegal,
}

/// One token: its type, its text and its byte offset in the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub typ: TokenType,
    pub literal: String,
    pub pos: usize,
}

/// Tokenizes a guard expression.
pub struct Lexer<'a> {
    input: &'a [u8],
    pos: usize,
    read_pos: usize,
    ch: u8,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        let mut l = Lexer {
            input: input.as_bytes(),
            pos: 0,
            read_pos: 0,
            ch: 0,
        };
        l.read_char();
        l
    }

    fn read_char(&mut self) {
        self.ch = self.input.get(self.read_pos).copied().unwrap_or(0);
        self.pos = self.read_pos;
        self.read_pos += 1;
    }

    fn peek_char(&self) -> u8 {
        self.input.get(self.read_pos).copied().unwrap_or(0)
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.ch, b' ' | b'\t' | b'\n' | b'\r') {
            self.read_char();
        }
    }

    fn tok(typ: TokenType, literal: &str, pos: usize) -> Token {
        Token {
            typ,
            literal: literal.to_string(),
            pos,
        }
    }

    /// Returns the next token. After the end of input it keeps returning
    /// [`TokenType::Eof`].
    pub fn next_token(&mut self) -> Token {
        use TokenType as T;
        self.skip_whitespace();
        let pos = self.pos;
        // A NUL byte inside the input ends the stream in Go too (it is the
        // lexer's end sentinel); an input of "a\0b" lexes as `a` then EOF
        // there, so the same here.
        let single = |t: T, s: &str| Self::tok(t, s, pos);
        let tok = match self.ch {
            0 => return single(T::Eof, ""),
            b'(' => single(T::LParen, "("),
            b')' => single(T::RParen, ")"),
            b'[' => single(T::LBracket, "["),
            b']' => single(T::RBracket, "]"),
            b'{' => single(T::LBrace, "{"),
            b'}' => single(T::RBrace, "}"),
            b'.' => single(T::Dot, "."),
            b',' => single(T::Comma, ","),
            b':' => single(T::Colon, ":"),
            b'+' => single(T::Plus, "+"),
            b'-' => single(T::Minus, "-"),
            b'*' => single(T::Star, "*"),
            b'/' => single(T::Slash, "/"),
            b'%' => single(T::Percent, "%"),
            b'>' | b'<' | b'=' | b'!' | b'&' | b'|' => {
                let c = self.ch;
                let doubled = match c {
                    b'>' | b'<' | b'=' | b'!' => self.peek_char() == b'=',
                    _ => self.peek_char() == c,
                };
                if doubled {
                    self.read_char();
                    let (t, s) = match c {
                        b'>' => (T::Gte, ">="),
                        b'<' => (T::Lte, "<="),
                        b'=' => (T::Eq, "=="),
                        b'!' => (T::Neq, "!="),
                        b'&' => (T::And, "&&"),
                        _ => (T::Or, "||"),
                    };
                    single(t, s)
                } else {
                    match c {
                        b'>' => single(T::Gt, ">"),
                        b'<' => single(T::Lt, "<"),
                        b'=' => single(T::Assign, "="),
                        b'!' => single(T::Not, "!"),
                        _ => single(T::Illegal, &(c as char).to_string()),
                    }
                }
            }
            b'"' | b'\'' => {
                let quote = self.ch;
                self.read_char();
                let (literal, closed) = self.read_string(quote);
                return if closed {
                    Self::tok(T::String, &literal, pos)
                } else {
                    let mut lit = (quote as char).to_string();
                    lit.push_str(&literal);
                    Self::tok(T::Illegal, &lit, pos)
                };
            }
            c if is_letter(c) => {
                let literal = self.read_identifier();
                let t = match literal.as_str() {
                    "true" => T::True,
                    "false" => T::False,
                    _ => T::Identifier,
                };
                return Self::tok(t, &literal, pos);
            }
            c if c.is_ascii_digit() => {
                let literal = self.read_number();
                return Self::tok(T::Number, &literal, pos);
            }
            c => single(T::Illegal, &String::from_utf8_lossy(&[c])),
        };
        self.read_char();
        tok
    }

    fn read_identifier(&mut self) -> String {
        let start = self.pos;
        while is_letter(self.ch) || self.ch.is_ascii_digit() {
            self.read_char();
        }
        String::from_utf8_lossy(&self.input[start..self.pos]).into_owned()
    }

    fn read_number(&mut self) -> String {
        let start = self.pos;
        while self.ch.is_ascii_digit() {
            self.read_char();
        }
        if self.ch == b'.' && self.peek_char().is_ascii_digit() {
            self.read_char();
            while self.ch.is_ascii_digit() {
                self.read_char();
            }
        }
        String::from_utf8_lossy(&self.input[start..self.pos]).into_owned()
    }

    /// Reads up to and including the closing quote; `closed` is false when
    /// the input ended first.
    fn read_string(&mut self, quote: u8) -> (String, bool) {
        let mut out = Vec::new();
        while self.ch != 0 && self.ch != quote {
            if self.ch == b'\\' && self.peek_char() == quote {
                self.read_char();
            }
            out.push(self.ch);
            self.read_char();
        }
        let s = String::from_utf8_lossy(&out).into_owned();
        if self.ch != quote {
            return (s, false);
        }
        self.read_char();
        (s, true)
    }
}

fn is_letter(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

/// All tokens of `input`, ending with one [`TokenType::Eof`].
pub fn tokenize(input: &str) -> Vec<Token> {
    let mut l = Lexer::new(input);
    let mut out = Vec::new();
    loop {
        let t = l.next_token();
        let eof = t.typ == TokenType::Eof;
        out.push(t);
        if eof {
            return out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenType as T;

    fn types(s: &str) -> Vec<TokenType> {
        tokenize(s).into_iter().map(|t| t.typ).collect()
    }

    #[test]
    fn operators_and_literals() {
        assert_eq!(
            types("balances[from] >= amount && to != address(0)"),
            vec![
                T::Identifier,
                T::LBracket,
                T::Identifier,
                T::RBracket,
                T::Gte,
                T::Identifier,
                T::And,
                T::Identifier,
                T::Neq,
                T::Identifier,
                T::LParen,
                T::Number,
                T::RParen,
                T::Eof
            ]
        );
        assert_eq!(
            types("1.5 'a' \"b\" true false"),
            vec![T::Number, T::String, T::String, T::True, T::False, T::Eof]
        );
        assert_eq!(tokenize("1.5")[0].literal, "1.5");
        assert_eq!(tokenize("x.y")[1].typ, T::Dot);
    }

    // go-pflow lexer_regression_test.go: a lone & or | is illegal, not EOF.
    #[test]
    fn single_ampersand_and_pipe_are_illegal() {
        assert_eq!(types("a > 0 & b > 0")[3], T::Illegal);
        assert_eq!(types("a | b")[1], T::Illegal);
        assert_eq!(types("a # b")[1], T::Illegal);
    }

    #[test]
    fn unterminated_string_is_illegal() {
        let t = tokenize("'abc");
        assert_eq!(t[0].typ, T::Illegal);
        assert_eq!(t[0].literal, "'abc");
    }

    #[test]
    fn escaped_quote() {
        assert_eq!(tokenize(r#""a\"b""#)[0].literal, "a\"b");
    }

    #[test]
    fn positions() {
        let t = tokenize("ab >= 3");
        assert_eq!((t[0].pos, t[1].pos, t[2].pos), (0, 3, 6));
    }
}
