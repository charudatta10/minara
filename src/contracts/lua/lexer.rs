#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Function,
    End,
    If,
    Then,
    Elseif,
    Else,
    While,
    Do,
    For,
    In,
    Return,
    Local,
    True,
    False,
    Nil,
    Break,
    Repeat,
    Until,
    And,
    Or,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Assign,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semicolon,
    Colon,
    Dot,
    Hash,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Number(u64),
    Str(Vec<u8>),
    Kw(Keyword),
    Op(Operator),
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: u32,
}

pub fn lex(source: &str) -> Result<Vec<Token>, String> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut pos = 0usize;
    let mut line = 1u32;

    while pos < bytes.len() {
        let c = bytes[pos] as char;

        if c.is_whitespace() {
            if c == '\n' {
                line += 1;
            }
            pos += 1;
            continue;
        }

        if c == '-' && pos + 1 < bytes.len() && bytes[pos + 1] as char == '-' {
            pos += 2;
            if pos + 1 < bytes.len() && bytes[pos] as char == '[' && bytes[pos + 1] as char == '[' {
                pos += 2;
                let start_line = line;
                let mut closed = false;
                while pos + 1 < bytes.len() {
                    if bytes[pos] as char == ']' && bytes[pos + 1] as char == ']' {
                        pos += 2;
                        closed = true;
                        break;
                    }
                    if bytes[pos] as char == '\n' {
                        line += 1;
                    }
                    pos += 1;
                }
                if !closed {
                    return Err(format!(
                        "Unterminated block comment starting at line {}",
                        start_line
                    ));
                }
            } else {
                while pos < bytes.len() && bytes[pos] as char != '\n' {
                    pos += 1;
                }
            }
            continue;
        }

        if c == '"' || c == '\'' {
            let quote = c;
            pos += 1;
            let mut value = Vec::new();
            loop {
                if pos >= bytes.len() {
                    return Err(format!("Unterminated string literal at line {}", line));
                }
                let ch = bytes[pos] as char;
                if ch == quote {
                    pos += 1;
                    break;
                }
                if ch == '\n' {
                    return Err(format!("Unterminated string literal at line {}", line));
                }
                if ch == '\\' {
                    pos += 1;
                    if pos >= bytes.len() {
                        return Err(format!("Unterminated string escape at line {}", line));
                    }
                    let esc = bytes[pos] as char;
                    pos += 1;
                    match esc {
                        'n' => value.push(b'\n'),
                        't' => value.push(b'\t'),
                        'r' => value.push(b'\r'),
                        '0' => value.push(0),
                        'a' => value.push(7),
                        'b' => value.push(8),
                        'f' => value.push(12),
                        'v' => value.push(11),
                        '\\' => value.push(b'\\'),
                        '"' => value.push(b'"'),
                        '\'' => value.push(b'\''),
                        'x' => {
                            if pos + 1 < bytes.len() {
                                let hex = source
                                    .get(pos..pos + 2)
                                    .ok_or_else(|| "bad escape".to_string())?;
                                let val = u8::from_str_radix(hex, 16)
                                    .map_err(|_| format!("Invalid \\x escape at line {}", line))?;
                                value.push(val);
                                pos += 2;
                            } else {
                                return Err(format!("Invalid \\x escape at line {}", line));
                            }
                        }
                        other => {
                            return Err(format!(
                                "Unsupported escape '\\{}' at line {}",
                                other, line
                            ))
                        }
                    }
                } else {
                    value.push(ch as u8);
                    pos += 1;
                }
            }
            tokens.push(Token {
                kind: TokenKind::Str(value),
                line,
            });
            continue;
        }

        if c.is_ascii_digit() {
            let start = pos;
            let val = if c == '0'
                && pos + 1 < bytes.len()
                && (bytes[pos + 1] as char == 'x' || bytes[pos + 1] as char == 'X')
            {
                pos += 2;
                let hex_start = pos;
                while pos < bytes.len() && (bytes[pos] as char).is_ascii_hexdigit() {
                    pos += 1;
                }
                if pos == hex_start {
                    return Err(format!("Invalid hex literal at line {}", line));
                }
                let hex_str = &source[hex_start..pos];
                u64::from_str_radix(hex_str, 16)
                    .map_err(|_| format!("Hex literal too large at line {}", line))?
            } else {
                while pos < bytes.len() && (bytes[pos] as char).is_ascii_digit() {
                    pos += 1;
                }
                let dec_str = &source[start..pos];
                dec_str
                    .parse::<u64>()
                    .map_err(|_| format!("Integer literal too large at line {}", line))?
            };
            if pos < bytes.len() && bytes[pos] as char == '.' {
                let next = if pos + 1 < bytes.len() {
                    bytes[pos + 1] as char
                } else {
                    '\0'
                };
                if next.is_ascii_digit() {
                    return Err(format!(
                        "Floating point literals are not supported (line {})",
                        line
                    ));
                }
            }
            if pos < bytes.len() && (bytes[pos] as char == 'e' || bytes[pos] as char == 'E') {
                return Err(format!(
                    "Floating point literals are not supported (line {})",
                    line
                ));
            }
            tokens.push(Token {
                kind: TokenKind::Number(val),
                line,
            });
            continue;
        }

        if c.is_ascii_alphabetic() || c == '_' {
            let start = pos;
            while pos < bytes.len()
                && ((bytes[pos] as char).is_ascii_alphanumeric() || bytes[pos] as char == '_')
            {
                pos += 1;
            }
            let word = &source[start..pos];
            let kind = match word {
                "function" => TokenKind::Kw(Keyword::Function),
                "end" => TokenKind::Kw(Keyword::End),
                "if" => TokenKind::Kw(Keyword::If),
                "then" => TokenKind::Kw(Keyword::Then),
                "elseif" => TokenKind::Kw(Keyword::Elseif),
                "else" => TokenKind::Kw(Keyword::Else),
                "while" => TokenKind::Kw(Keyword::While),
                "do" => TokenKind::Kw(Keyword::Do),
                "for" => TokenKind::Kw(Keyword::For),
                "in" => TokenKind::Kw(Keyword::In),
                "return" => TokenKind::Kw(Keyword::Return),
                "local" => TokenKind::Kw(Keyword::Local),
                "true" => TokenKind::Kw(Keyword::True),
                "false" => TokenKind::Kw(Keyword::False),
                "nil" => TokenKind::Kw(Keyword::Nil),
                "break" => TokenKind::Kw(Keyword::Break),
                "repeat" => TokenKind::Kw(Keyword::Repeat),
                "until" => TokenKind::Kw(Keyword::Until),
                "and" => TokenKind::Kw(Keyword::And),
                "or" => TokenKind::Kw(Keyword::Or),
                "not" => TokenKind::Kw(Keyword::Not),
                _ => TokenKind::Ident(word.to_string()),
            };
            tokens.push(Token { kind, line });
            continue;
        }

        let two = if pos + 1 < bytes.len() {
            Some((bytes[pos] as char, bytes[pos + 1] as char))
        } else {
            None
        };
        let kind = match two {
            Some(('.', '.')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Concat))
            }
            Some(('=', '=')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Eq))
            }
            Some(('~', '=')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Ne))
            }
            Some(('<', '=')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Le))
            }
            Some(('>', '=')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Ge))
            }
            Some(('<', '<')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Shl))
            }
            Some(('>', '>')) => {
                pos += 2;
                Some(TokenKind::Op(Operator::Shr))
            }
            _ => None,
        };
        if let Some(k) = kind {
            tokens.push(Token { kind: k, line });
            continue;
        }

        let single = match c {
            '+' => Operator::Plus,
            '-' => Operator::Minus,
            '*' => Operator::Star,
            '/' => Operator::Slash,
            '%' => Operator::Percent,
            '=' => Operator::Assign,
            '(' => Operator::LParen,
            ')' => Operator::RParen,
            '{' => Operator::LBrace,
            '}' => Operator::RBrace,
            '[' => Operator::LBracket,
            ']' => Operator::RBracket,
            ',' => Operator::Comma,
            ';' => Operator::Semicolon,
            ':' => Operator::Colon,
            '.' => Operator::Dot,
            '#' => Operator::Hash,
            '<' => Operator::Lt,
            '>' => Operator::Gt,
            '&' => Operator::BitAnd,
            '|' => Operator::BitOr,
            '~' => Operator::BitXor,
            _ => {
                return Err(format!("Unexpected character '{}' at line {}", c, line));
            }
        };
        tokens.push(Token {
            kind: TokenKind::Op(single),
            line,
        });
        pos += 1;
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        line,
    });
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lex_basic_tokens() {
        let toks = lex("local x = 42").unwrap();
        assert_eq!(toks[0].kind, TokenKind::Kw(Keyword::Local));
        assert_eq!(toks[1].kind, TokenKind::Ident("x".to_string()));
        assert_eq!(toks[2].kind, TokenKind::Op(Operator::Assign));
        assert_eq!(toks[3].kind, TokenKind::Number(42));
        assert_eq!(toks[4].kind, TokenKind::Eof);
    }

    #[test]
    fn test_lex_operators() {
        let toks = lex("a .. b ~= c <= d >= e").unwrap();
        let kinds: Vec<TokenKind> = toks.iter().map(|t| t.kind.clone()).collect();
        assert_eq!(kinds[1], TokenKind::Op(Operator::Concat));
        assert_eq!(kinds[3], TokenKind::Op(Operator::Ne));
        assert_eq!(kinds[5], TokenKind::Op(Operator::Le));
        assert_eq!(kinds[7], TokenKind::Op(Operator::Ge));
    }

    #[test]
    fn test_lex_strings_and_escapes() {
        let toks = lex(r#""hello\nworld""#).unwrap();
        if let TokenKind::Str(s) = &toks[0].kind {
            assert_eq!(s, &b"hello\nworld".to_vec());
        } else {
            panic!("expected string");
        }
    }

    #[test]
    fn test_lex_comments() {
        let toks = lex("-- line comment\n42 --[[ block\ncomment ]] 7").unwrap();
        let nums: Vec<u64> = toks
            .iter()
            .filter_map(|t| match &t.kind {
                TokenKind::Number(n) => Some(*n),
                _ => None,
            })
            .collect();
        assert_eq!(nums, vec![42, 7]);
    }

    #[test]
    fn test_lex_hex() {
        let toks = lex("0xFF").unwrap();
        assert_eq!(toks[0].kind, TokenKind::Number(255));
    }

    #[test]
    fn test_lex_float_error() {
        assert!(lex("1.5").is_err());
    }

    #[test]
    fn test_lex_unterminated_string() {
        assert!(lex("\"abc").is_err());
    }
}
