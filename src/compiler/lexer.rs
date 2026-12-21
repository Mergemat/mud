use super::ast::{Literal, Type};
use super::{Result, Span};

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub span: Span,
    pub kind: TokenKind,
}
#[derive(Debug, Clone)]
pub(super) enum TokenKind {
    Word(String),
    Text(String),
    Number(Literal),
    Symbol(&'static str),
    End,
}

pub(super) fn scan(source: &str, mut pos: Span) -> Result<Vec<Token>> {
    let mut output = Vec::new();
    let bytes = source.as_bytes();
    let mut p = 0;
    while p < bytes.len() {
        if output.len() >= 65_536 {
            return Err(pos.error("SOURCE_LIMIT", "a file can contain at most 65536 tokens"));
        }
        pos.start = p;
        let kind = match bytes[p] {
            b'\n' => {
                pos.line += 1;
                pos.column = 1;
                p += 1;
                continue;
            }
            b' ' | b'\r' | b'\t' => {
                p += 1;
                pos.column += 1;
                continue;
            }
            b'/' if bytes.get(p + 1) == Some(&b'/') => {
                p += source[p..].find('\n').unwrap_or(bytes.len() - p);
                pos.column += source[pos.start..p].chars().count();
                continue;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                p += 1;
                while bytes
                    .get(p)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    p += 1;
                }
                if p - pos.start > 128 {
                    return Err(pos.error(
                        "IDENTIFIER_LIMIT",
                        "identifiers can contain at most 128 characters",
                    ));
                }
                TokenKind::Word(source[pos.start..p].into())
            }
            b'"' => {
                p += 1;
                let start = p;
                while p < bytes.len() && bytes[p] != b'"' {
                    if bytes[p].is_ascii_control() || bytes[p] == b'\\' {
                        return Err(pos.error(
                            "STRING",
                            "quoted strings do not support escapes or control characters",
                        ));
                    }
                    p += 1;
                }
                if p == bytes.len() {
                    return Err(pos.error("STRING", "unterminated string"));
                }
                let text = &source[start..p];
                p += 1;
                TokenKind::Text(text.into())
            }
            b'0'..=b'9' | b'.'
                if bytes[p] != b'.' || bytes.get(p + 1).is_some_and(u8::is_ascii_digit) =>
            {
                while bytes.get(p).is_some_and(u8::is_ascii_digit) {
                    p += 1;
                }
                if bytes.get(p) == Some(&b'.') && bytes.get(p + 1) != Some(&b'.') {
                    p += 1;
                    while bytes.get(p).is_some_and(u8::is_ascii_digit) {
                        p += 1;
                    }
                }
                if matches!(bytes.get(p), Some(b'e' | b'E')) {
                    p += 1;
                    if matches!(bytes.get(p), Some(b'+' | b'-')) {
                        p += 1;
                    }
                    let exp = p;
                    while bytes.get(p).is_some_and(u8::is_ascii_digit) {
                        p += 1;
                    }
                    if p == exp {
                        return Err(pos.error("NUMBER", "missing digits in exponent"));
                    }
                }
                let number = &source[pos.start..p];
                let unit = p;
                while bytes.get(p).is_some_and(u8::is_ascii_alphabetic) {
                    p += 1;
                }
                let suffix = &source[unit..p];
                let ty = match suffix {
                    "" => Type::Float,
                    "Hz" => Type::Hz,
                    "ms" | "s" => Type::Ms,
                    "dB" => Type::Db,
                    suffix => {
                        return Err(pos.error(
                            "UNIT",
                            format!("unknown unit '{suffix}', expected Hz, ms, s or dB"),
                        ));
                    }
                };
                // Round to MUD's Float only after scaling seconds. Otherwise
                // 0.127s can exceed a parameter's upper bound of 127ms.
                let invalid = |_| pos.error("NUMBER", "invalid numeric literal");
                let value = if suffix == "s" {
                    (number.parse::<f64>().map_err(invalid)? * 1000.0) as f32
                } else {
                    number.parse::<f32>().map_err(invalid)?
                };
                if !value.is_finite() {
                    return Err(
                        pos.error("NUMBER", "numeric literal exceeds the finite Float range")
                    );
                }
                TokenKind::Number(Literal { value, ty })
            }
            _ => {
                let op = match bytes.get(p..p + 2) {
                    Some(b"==") => "==",
                    Some(b"!=") => "!=",
                    Some(b"<=") => "<=",
                    Some(b">=") => ">=",
                    Some(b"&&") => "&&",
                    Some(b"||") => "||",
                    Some(b"|>") => "|>",
                    Some(b"->") => "->",
                    Some(b"..") => "..",
                    _ => match bytes[p] {
                        b'{' => "{",
                        b'}' => "}",
                        b'[' => "[",
                        b']' => "]",
                        b'(' => "(",
                        b')' => ")",
                        b'.' => ".",
                        b',' => ",",
                        b':' => ":",
                        b';' => ";",
                        b'=' => "=",
                        b'+' => "+",
                        b'-' => "-",
                        b'*' => "*",
                        b'/' => "/",
                        b'%' => "%",
                        b'<' => "<",
                        b'>' => ">",
                        b'!' => "!",
                        _ => {
                            return Err(pos.error(
                                "CHARACTER",
                                format!(
                                    "unexpected character {:?}",
                                    source[p..].chars().next().unwrap()
                                ),
                            ));
                        }
                    },
                };
                p += op.len();
                TokenKind::Symbol(op)
            }
        };
        pos.end = p;
        output.push(Token {
            kind,
            span: pos.clone(),
        });
        pos.column += source[pos.start..p].chars().count();
    }
    pos.start = p;
    pos.end = p;
    output.push(Token {
        span: pos,
        kind: TokenKind::End,
    });
    Ok(output)
}
