/// Lightweight zero-dependency arithmetic evaluator for inline Command Palette calculations.
/// Supports `+`, `-`, `*`, `/`, `%`, `^`, parentheses, and decimal numbers (`.` or `,`).
pub fn eval_math(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    // Must contain at least one digit and one operator (avoid evaluating bare numbers like "2026")
    let has_digit = s.bytes().any(|b| b.is_ascii_digit());
    let has_op = s
        .bytes()
        .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'^' | b'(' | b')'));
    if !has_digit || !has_op {
        return None;
    }
    let normalized = s.replace(',', ".").replace('×', "*").replace('÷', "/");
    let tokens = tokenize(&normalized)?;
    let mut pos = 0;
    let val = parse_expr(&tokens, &mut pos)?;
    if pos != tokens.len() || !val.is_finite() {
        return None;
    }
    Some(format_number(val))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Tok>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' => i += 1,
            b'+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            b'-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            b'*' => {
                out.push(Tok::Star);
                i += 1;
            }
            b'/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            b'%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            b'^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                let n: f64 = s[start..i].parse().ok()?;
                out.push(Tok::Num(n));
            }
            _ => return None,
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn parse_expr(t: &[Tok], pos: &mut usize) -> Option<f64> {
    let mut v = parse_term(t, pos)?;
    while let Some(&tok) = t.get(*pos) {
        match tok {
            Tok::Plus => {
                *pos += 1;
                v += parse_term(t, pos)?;
            }
            Tok::Minus => {
                *pos += 1;
                v -= parse_term(t, pos)?;
            }
            _ => break,
        }
    }
    Some(v)
}

fn parse_term(t: &[Tok], pos: &mut usize) -> Option<f64> {
    let mut v = parse_power(t, pos)?;
    while let Some(&tok) = t.get(*pos) {
        match tok {
            Tok::Star => {
                *pos += 1;
                v *= parse_power(t, pos)?;
            }
            Tok::Slash => {
                *pos += 1;
                let rhs = parse_power(t, pos)?;
                if rhs == 0.0 {
                    return None;
                }
                v /= rhs;
            }
            Tok::Percent => {
                *pos += 1;
                let rhs = parse_power(t, pos)?;
                if rhs == 0.0 {
                    return None;
                }
                v %= rhs;
            }
            _ => break,
        }
    }
    Some(v)
}

fn parse_power(t: &[Tok], pos: &mut usize) -> Option<f64> {
    let base = parse_unary(t, pos)?;
    if matches!(t.get(*pos), Some(Tok::Caret)) {
        *pos += 1;
        let exp = parse_power(t, pos)?;
        return Some(base.powf(exp));
    }
    Some(base)
}

fn parse_unary(t: &[Tok], pos: &mut usize) -> Option<f64> {
    match t.get(*pos) {
        Some(Tok::Plus) => {
            *pos += 1;
            parse_unary(t, pos)
        }
        Some(Tok::Minus) => {
            *pos += 1;
            Some(-parse_unary(t, pos)?)
        }
        _ => parse_primary(t, pos),
    }
}

fn parse_primary(t: &[Tok], pos: &mut usize) -> Option<f64> {
    match t.get(*pos)? {
        Tok::Num(n) => {
            *pos += 1;
            Some(*n)
        }
        Tok::LParen => {
            *pos += 1;
            let v = parse_expr(t, pos)?;
            if !matches!(t.get(*pos), Some(Tok::RParen)) {
                return None;
            }
            *pos += 1;
            Some(v)
        }
        _ => None,
    }
}

fn format_number(val: f64) -> String {
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{:.6}", val);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
