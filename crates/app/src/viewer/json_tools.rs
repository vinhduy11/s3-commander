//! JSON validation with an error position, plus Format and Minify that work on the token text, so number
//! literals, escapes and key order are never changed (a parse and print round trip would) (`json_tools.ts`).

use super::text_kind::LineEnding;

/// Deeper than this is refused (a recursive parser must not overflow the stack on `[[[[...`); the TS original
/// had the engine's own limit. Not a JSON rule.
const MAX_DEPTH: usize = 1000;

/// `offset` counts UTF-16 units like the TS original; `line` and `column` start at 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
}

struct Failure {
    message: String,
    /// Byte offset into the text.
    at: usize,
}

fn fail<T>(message: impl Into<String>, at: usize) -> Result<T, Failure> {
    Err(Failure { message: message.into(), at })
}

/// Splits valid JSON into tokens (structure characters and raw value text); fails with the position otherwise.
struct Lexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    depth: usize,
    out: Vec<&'a str>,
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn skip(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn unexpected<T>(&self, what: &str) -> Result<T, Failure> {
        match self.text[self.at..].chars().next() {
            None => fail("Unexpected end of input", self.at),
            Some(char) => fail(format!("Unexpected '{char}'{what}"), self.at),
        }
    }

    fn digits(&mut self) -> Result<(), Failure> {
        if !matches!(self.peek(), Some(b'0'..=b'9')) {
            return self.unexpected(", expected a digit");
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        Ok(())
    }

    fn string(&mut self) -> Result<(), Failure> {
        let start = self.at;
        self.at += 1;
        loop {
            let Some(byte) = self.peek() else { return fail("Unexpected end of input", self.at) };
            match byte {
                b'"' => break,
                0..=0x1f => return fail("Unexpected control character in a string", self.at),
                b'\\' => {
                    match self.bytes.get(self.at + 1) {
                        Some(b'u') => {
                            let hex = self.bytes.get(self.at + 2..self.at + 6);
                            if !hex.is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)) {
                                return fail("Invalid \\u escape", self.at);
                            }
                            self.at += 6;
                        }
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => self.at += 2,
                        _ => return fail("Invalid escape sequence", self.at),
                    }
                }
                _ => self.at += 1,
            }
        }
        self.at += 1;
        self.out.push(&self.text[start..self.at]);
        Ok(())
    }

    fn number(&mut self) -> Result<(), Failure> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        if self.peek() == Some(b'0') {
            self.at += 1;
        } else {
            self.digits()?;
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        self.out.push(&self.text[start..self.at]);
        Ok(())
    }

    fn literal(&mut self, word: &'static str) -> Result<(), Failure> {
        if !self.text[self.at..].starts_with(word) {
            return self.unexpected("");
        }
        self.out.push(&self.text[self.at..self.at + word.len()]);
        self.at += word.len();
        Ok(())
    }

    fn push_char(&mut self) {
        self.out.push(&self.text[self.at..self.at + 1]);
        self.at += 1;
    }

    fn container(&mut self, object: bool) -> Result<(), Failure> {
        let close = if object { b'}' } else { b']' };
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return fail("Nesting is too deep", self.at);
        }
        self.push_char();
        self.skip();
        if self.peek() == Some(close) {
            self.push_char();
            self.depth -= 1;
            return Ok(());
        }
        loop {
            self.skip();
            if object {
                if self.peek() != Some(b'"') {
                    return self.unexpected(", expected a string key");
                }
                self.string()?;
                self.skip();
                if self.peek() != Some(b':') {
                    return self.unexpected(", expected ':'");
                }
                self.push_char();
            }
            self.value()?;
            self.skip();
            match self.peek() {
                Some(b',') => self.push_char(),
                Some(byte) if byte == close => {
                    self.push_char();
                    self.depth -= 1;
                    return Ok(());
                }
                _ => return self.unexpected(&format!(", expected ',' or '{}'", close as char)),
            }
        }
    }

    fn value(&mut self) -> Result<(), Failure> {
        self.skip();
        match self.peek() {
            Some(b'{') => self.container(true),
            Some(b'[') => self.container(false),
            Some(b'"') => self.string(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.literal("true"),
            Some(b'f') => self.literal("false"),
            Some(b'n') => self.literal("null"),
            _ => self.unexpected(""),
        }
    }
}

fn tokenize(text: &str) -> Result<Vec<&str>, Failure> {
    let mut lexer = Lexer { text, bytes: text.as_bytes(), at: 0, depth: 0, out: Vec::new() };
    lexer.value()?;
    lexer.skip();
    if lexer.at < text.len() {
        return fail("Unexpected data after the end of the value", lexer.at);
    }
    Ok(lexer.out)
}

fn located(failure: Failure, text: &str) -> JsonError {
    let before = &text[..failure.at];
    let offset = before.encode_utf16().count();
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |last| last.encode_utf16().count()) + 1;
    JsonError { message: failure.message, offset, line, column }
}

fn run<T>(text: &str, action: impl FnOnce(Vec<&str>) -> T) -> Result<T, JsonError> {
    tokenize(text).map(action).map_err(|failure| located(failure, text))
}

pub fn validate_json(text: &str) -> Result<(), JsonError> {
    run(text, |_| ())
}

fn ends_with_newline(text: &str) -> bool {
    text.trim_end_matches([' ', '\t', '\r']).ends_with('\n')
}

fn rewrite(text: &str, eol: LineEnding, build: impl FnOnce(Vec<&str>) -> String) -> Result<String, JsonError> {
    let rewritten = run(text, build)?;
    Ok(if ends_with_newline(text) { rewritten + eol.as_str() } else { rewritten })
}

/// Pretty-prints with 2 spaces; empty containers stay on one line.
pub fn format_json(text: &str, eol: LineEnding) -> Result<String, JsonError> {
    rewrite(text, eol, |tokens| {
        let eol = eol.as_str();
        let mut depth = 0usize;
        let mut out = String::new();
        let line = |depth: usize| format!("{eol}{}", "  ".repeat(depth));
        let mut index = 0;
        while index < tokens.len() {
            let token = tokens[index];
            match token {
                "{" | "[" => {
                    let closer = if token == "{" { "}" } else { "]" };
                    if tokens.get(index + 1) == Some(&closer) {
                        out.push_str(token);
                        out.push_str(closer);
                        index += 1;
                    } else {
                        depth += 1;
                        out.push_str(token);
                        out.push_str(&line(depth));
                    }
                }
                "}" | "]" => {
                    depth = depth.saturating_sub(1);
                    out.push_str(&line(depth));
                    out.push_str(token);
                }
                "," => {
                    out.push(',');
                    out.push_str(&line(depth));
                }
                ":" => out.push_str(": "),
                _ => out.push_str(token),
            }
            index += 1;
        }
        out
    })
}

/// Removes all whitespace outside strings.
pub fn minify_json(text: &str, eol: LineEnding) -> Result<String, JsonError> {
    rewrite(text, eol, |tokens| tokens.concat())
}

#[cfg(test)]
#[path = "json_tools_tests.rs"]
mod tests;
