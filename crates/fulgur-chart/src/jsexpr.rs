//! A formatter function written in a small subset of JavaScript, such as
//! `(v) => v >= 1000 ? (v / 1000).toFixed(1) + 'k' : v`.
//!
//! The subset is one function of one value whose body is a single expression: literals,
//! templates, arithmetic, comparison, `&&` / `||` / `!`, `?:`, and an allowlist of calls.
//! There are no loops, assignments, closures, property reads or host objects, so evaluating
//! an expression visits each node at most once. Anything outside the subset is a parse
//! error, as are sources past the limits below, which bound the work of one call. Within
//! them, results are the ones Node.js gives (see `tools/jsexpr-cases.mjs`).
//!
//! Functions whose result may differ between platforms (`Math.pow`, `Math.log10`, the
//! clock, random numbers) are left out to keep the output deterministic.

use std::cmp::Ordering;

use crate::d3format::{js_round, js_to_string, to_fixed, to_locale_string};
use crate::frontend::chartjs::js_string_to_number;

/// Longest accepted source, in bytes.
const MAX_SOURCE_BYTES: usize = 2048;
/// Deepest accepted nesting, of the source and of the parsed tree. Bounds the stack used
/// by parsing, evaluating and dropping an expression.
const MAX_DEPTH: usize = 64;
/// Longest string an evaluation may take or build, in bytes.
const MAX_STRING_BYTES: usize = 4096;
/// Most nodes in an expression.
const MAX_NODES: usize = 128;
/// Most `toFixed` and `toLocaleString` calls in an expression, the costliest nodes.
const MAX_FORMAT_CALLS: usize = 16;

/// Most fraction digits of `toFixed`; JavaScript allows 100.
const MAX_FIXED_DIGITS: f64 = 20.0;

/// A JavaScript primitive.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
}

impl Value {
    fn to_number(&self) -> f64 {
        match self {
            Value::Num(x) => *x,
            Value::Str(s) => string_to_number(s),
            Value::Bool(b) => f64::from(u8::from(*b)),
            Value::Null => 0.0,
        }
    }

    fn into_string(self) -> String {
        match self {
            Value::Num(x) => js_to_string(x),
            Value::Str(s) => s,
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".to_owned(),
        }
    }

    fn is_truthy(&self) -> bool {
        match self {
            Value::Num(x) => *x != 0.0 && !x.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::Bool(b) => *b,
            Value::Null => false,
        }
    }

    fn strictly_equals(&self, other: &Value) -> bool {
        self == other
    }

    fn loosely_equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Null, _) | (_, Value::Null) => self == other,
            (Value::Str(a), Value::Str(b)) => a == b,
            _ => self.to_number() == other.to_number(),
        }
    }

    fn compare(&self, other: &Value) -> Option<Ordering> {
        match (self, other) {
            // JavaScript orders strings by UTF-16 code unit.
            (Value::Str(a), Value::Str(b)) => Some(a.encode_utf16().cmp(b.encode_utf16())),
            _ => self.to_number().partial_cmp(&other.to_number()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinaryOp {
    Or,
    And,
    StrictEq,
    StrictNe,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

/// Binary operators with their precedence; a longer operator precedes its prefixes.
const BINARY_OPS: [(&str, BinaryOp, u8); 15] = [
    ("===", BinaryOp::StrictEq, 3),
    ("!==", BinaryOp::StrictNe, 3),
    ("==", BinaryOp::Eq, 3),
    ("!=", BinaryOp::Ne, 3),
    ("<=", BinaryOp::Le, 4),
    (">=", BinaryOp::Ge, 4),
    ("||", BinaryOp::Or, 1),
    ("&&", BinaryOp::And, 2),
    ("<", BinaryOp::Lt, 4),
    (">", BinaryOp::Gt, 4),
    ("+", BinaryOp::Add, 5),
    ("-", BinaryOp::Sub, 5),
    ("*", BinaryOp::Mul, 6),
    ("/", BinaryOp::Div, 6),
    ("%", BinaryOp::Rem, 6),
];

/// JavaScript operators that would otherwise read as a supported one.
const UNSUPPORTED_OPS: [&str; 7] = ["**", "??", "?.", "++", "--", "<<", ">>"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnaryOp {
    Neg,
    Plus,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Function {
    Abs,
    Ceil,
    Floor,
    Max,
    Min,
    Round,
    Trunc,
    Number,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    /// `toFixed`
    Fixed,
    /// `toLocaleString`
    LocaleText,
    /// `toString`
    Text,
}

#[derive(Clone, Debug)]
enum Expr {
    Literal(Value),
    Param,
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Conditional(Box<[Expr; 3]>),
    Template(Vec<Expr>),
    Call(Function, Vec<Expr>),
    Method(Method, Box<Expr>, Vec<Expr>),
}

/// A parsed formatter function.
#[derive(Clone, Debug)]
pub(crate) struct Formatter {
    body: Expr,
}

impl Formatter {
    /// Parses `v => expr`, `(v, ...) => expr`, `(v) => { return expr; }` or
    /// `function (v) { return expr; }`.
    pub(crate) fn parse(source: &str) -> Result<Self, String> {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(format!("the function exceeds {MAX_SOURCE_BYTES} bytes"));
        }
        let mut parser = Parser {
            source,
            pos: 0,
            depth: 0,
            nodes: 0,
            format_calls: 0,
            params: Vec::new(),
        };
        let body = parser.function()?;
        Ok(Self { body })
    }

    /// The function's result as text, or `None` when it is `null`.
    pub(crate) fn call(&self, value: &Value) -> Result<Option<String>, String> {
        if let Value::Str(text) = value {
            check_length(text.len())?;
        }
        Ok(match eval(&self.body, value)? {
            Value::Null => None,
            other => Some(other.into_string()),
        })
    }
}

/// JavaScript `Number(text)`. The chart data reader's conversion covers finite numbers only.
fn string_to_number(text: &str) -> f64 {
    let text = text.trim_matches(is_js_space);
    match text.strip_prefix(['+', '-']).unwrap_or(text) {
        "Infinity" => {}
        digits if digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') => {}
        _ => return js_string_to_number(text),
    }
    match text.parse::<f64>() {
        Ok(number) if number.is_infinite() => number,
        _ => js_string_to_number(text),
    }
}

fn check_length(bytes: usize) -> Result<(), String> {
    if bytes > MAX_STRING_BYTES {
        return Err(format!("a string exceeds {MAX_STRING_BYTES} bytes"));
    }
    Ok(())
}

/// An expression with the depth of its tree.
struct Node {
    expr: Expr,
    depth: usize,
}

struct Parser<'a> {
    source: &'a str,
    pos: usize,
    /// Nesting of the source at `pos`.
    depth: usize,
    nodes: usize,
    format_calls: usize,
    params: Vec<&'a str>,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn error(&self, message: impl std::fmt::Display) -> String {
        format!("{message} at offset {}", self.pos)
    }

    /// Skips white space and comments. Returns whether a line break was among them.
    fn skip_space(&mut self) -> Result<bool, String> {
        let mut line_break = false;
        while let Some(c) = self.peek() {
            let rest = self.rest();
            let skipped = if is_js_space(c) {
                c.len_utf8()
            } else if rest.starts_with("//") {
                rest.find(is_line_break).unwrap_or(rest.len())
            } else if let Some(comment) = rest.strip_prefix("/*") {
                let end = comment
                    .find("*/")
                    .ok_or_else(|| self.error("unterminated comment"))?;
                end + 4
            } else {
                break;
            };
            line_break |= rest[..skipped].contains(is_line_break);
            self.pos += skipped;
        }
        Ok(line_break)
    }

    fn eat(&mut self, token: &str) -> Result<bool, String> {
        self.skip_space()?;
        let found = self.rest().starts_with(token);
        if found {
            self.pos += token.len();
        }
        Ok(found)
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.eat(token)? {
            Ok(())
        } else {
            Err(self.error(format_args!("expected `{token}`")))
        }
    }

    fn identifier(&mut self) -> Result<Option<&'a str>, String> {
        self.skip_space()?;
        let rest = self.rest();
        if !rest.starts_with(is_identifier_start) {
            return Ok(None);
        }
        let end = rest.find(|c| !is_identifier_part(c)).unwrap_or(rest.len());
        self.pos += end;
        Ok(Some(&rest[..end]))
    }

    fn function(&mut self) -> Result<Expr, String> {
        let start = self.pos;
        let body = if self.identifier()? == Some("function") {
            // The optional name is of no use without recursion.
            self.identifier()?;
            self.expect("(")?;
            self.parameters()?;
            self.expect("{")?;
            self.return_block()?
        } else {
            self.pos = start;
            if self.eat("(")? {
                self.parameters()?;
            } else {
                self.parameter()?;
            }
            self.expect("=>")?;
            if self.eat("{")? {
                self.return_block()?
            } else {
                self.expression()?
            }
        };
        self.skip_space()?;
        if let Some(c) = self.peek() {
            return Err(self.error(format_args!("unexpected `{c}`")));
        }
        Ok(body.expr)
    }

    /// The parameters after `(`, through `)`.
    fn parameters(&mut self) -> Result<(), String> {
        while !self.eat(")")? {
            self.parameter()?;
            if !self.eat(",")? {
                return self.expect(")");
            }
        }
        Ok(())
    }

    fn parameter(&mut self) -> Result<(), String> {
        let name = self
            .identifier()?
            .filter(|name| !RESERVED.contains(name))
            .ok_or_else(|| self.error("expected a parameter name"))?;
        if self.params.contains(&name) {
            return Err(self.error(format_args!("duplicate parameter `{name}`")));
        }
        self.params.push(name);
        Ok(())
    }

    /// `return expr;` after `{`, through `}`.
    fn return_block(&mut self) -> Result<Node, String> {
        if self.identifier()? != Some("return") {
            return Err(self.error("expected `return` as the only statement"));
        }
        if self.skip_space()? {
            return Err(self.error("a line break after `return` ends the statement"));
        }
        let node = self.expression()?;
        self.eat(";")?;
        self.expect("}")?;
        Ok(node)
    }

    /// Runs `parse` one nesting level deeper.
    fn nested<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error("the expression is nested too deeply"));
        }
        let result = parse(self);
        self.depth -= 1;
        result
    }

    /// A node above children of which the deepest has depth `children`. Left-associative
    /// operators and method chains grow the tree without nesting the source.
    fn node(&mut self, expr: Expr, children: usize) -> Result<Node, String> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(self.error("the expression is too long"));
        }
        let depth = children + 1;
        if depth > MAX_DEPTH {
            return Err(self.error("the expression is nested too deeply"));
        }
        Ok(Node { expr, depth })
    }

    fn expression(&mut self) -> Result<Node, String> {
        self.nested(|p| {
            let condition = p.binary(1)?;
            p.reject_unsupported_operator()?;
            if !p.eat("?")? {
                return Ok(condition);
            }
            let yes = p.expression()?;
            p.expect(":")?;
            let no = p.expression()?;
            let depth = condition.depth.max(yes.depth).max(no.depth);
            p.node(
                Expr::Conditional(Box::new([condition.expr, yes.expr, no.expr])),
                depth,
            )
        })
    }

    fn reject_unsupported_operator(&mut self) -> Result<(), String> {
        self.skip_space()?;
        let rest = self.rest();
        for op in UNSUPPORTED_OPS {
            // `a?.5:b` is a conditional.
            let Some(after) = rest.strip_prefix(op) else {
                continue;
            };
            if op != "?." || !after.starts_with(is_digit) {
                return Err(self.error(format_args!("`{op}` is not supported")));
            }
        }
        Ok(())
    }

    /// Binary operators of at least `min` precedence, all left-associative.
    fn binary(&mut self, min: u8) -> Result<Node, String> {
        let mut left = self.unary()?;
        loop {
            self.reject_unsupported_operator()?;
            let rest = self.rest();
            let Some(&(token, op, precedence)) = BINARY_OPS
                .iter()
                .find(|(token, ..)| rest.starts_with(token))
                .filter(|(.., precedence)| *precedence >= min)
            else {
                return Ok(left);
            };
            self.pos += token.len();
            let right = self.binary(precedence + 1)?;
            let depth = left.depth.max(right.depth);
            left = self.node(
                Expr::Binary(op, Box::new(left.expr), Box::new(right.expr)),
                depth,
            )?;
        }
    }

    fn unary(&mut self) -> Result<Node, String> {
        self.reject_unsupported_operator()?;
        let op = match self.peek() {
            Some('-') => UnaryOp::Neg,
            Some('+') => UnaryOp::Plus,
            Some('!') => UnaryOp::Not,
            _ => return self.postfix(),
        };
        self.pos += 1;
        let operand = self.nested(Self::unary)?;
        self.node(Expr::Unary(op, Box::new(operand.expr)), operand.depth)
    }

    fn postfix(&mut self) -> Result<Node, String> {
        let mut node = self.primary()?;
        while self.eat(".")? {
            let name = self
                .identifier()?
                .ok_or_else(|| self.error("expected a method name"))?;
            let method = match name {
                "toFixed" => Method::Fixed,
                "toLocaleString" => Method::LocaleText,
                "toString" => Method::Text,
                _ => return Err(self.error(format_args!("`.{name}` is not supported"))),
            };
            self.format_calls += usize::from(method != Method::Text);
            if self.format_calls > MAX_FORMAT_CALLS {
                return Err(self.error("too many formatting calls"));
            }
            self.expect("(")?;
            let (args, depth) = self.arguments()?;
            let most = usize::from(method != Method::Text);
            if args.len() > most {
                return Err(self.error(format_args!("too many arguments to `{name}`")));
            }
            if method == Method::LocaleText
                && let Some(locale) = args.first()
                && !matches!(locale, Expr::Literal(Value::Str(tag)) if tag == "en-US")
            {
                return Err(self.error("the only supported locale is 'en-US'"));
            }
            let depth = depth.max(node.depth);
            node = self.node(Expr::Method(method, Box::new(node.expr), args), depth)?;
        }
        Ok(node)
    }

    /// Call arguments after `(`, through `)`, with the depth of the deepest.
    fn arguments(&mut self) -> Result<(Vec<Expr>, usize), String> {
        let mut args = Vec::new();
        let mut depth = 0;
        while !self.eat(")")? {
            let arg = self.expression()?;
            depth = depth.max(arg.depth);
            args.push(arg.expr);
            if !self.eat(",")? {
                self.expect(")")?;
                break;
            }
        }
        Ok((args, depth))
    }

    fn primary(&mut self) -> Result<Node, String> {
        self.skip_space()?;
        match self.peek() {
            Some('(') => {
                self.pos += 1;
                let node = self.expression()?;
                self.expect(")")?;
                Ok(node)
            }
            Some(quote @ ('"' | '\'')) => {
                self.pos += 1;
                let text = self.text(quote)?;
                self.pos += 1;
                self.node(Expr::Literal(Value::Str(text)), 0)
            }
            Some('`') => {
                self.pos += 1;
                self.template()
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let number = self.number()?;
                self.node(Expr::Literal(Value::Num(number)), 0)
            }
            Some(c) if is_identifier_start(c) => self.name(),
            _ => Err(self.error("expected an expression")),
        }
    }

    fn name(&mut self) -> Result<Node, String> {
        let name = self.identifier()?.unwrap_or_default();
        match self.params.iter().position(|param| *param == name) {
            Some(0) => return self.node(Expr::Param, 0),
            Some(_) => {
                return Err(self.error(format_args!(
                    "`{name}` is not available: only the first parameter (the value) is supported"
                )));
            }
            None => {}
        }
        let function = match name {
            "true" => return self.node(Expr::Literal(Value::Bool(true)), 0),
            "false" => return self.node(Expr::Literal(Value::Bool(false)), 0),
            "null" => return self.node(Expr::Literal(Value::Null), 0),
            "Number" => Function::Number,
            "String" => Function::String,
            "Math" => {
                let member = if self.eat(".")? {
                    self.identifier()?.unwrap_or_default()
                } else {
                    return Err(self.error("`Math` is not a value"));
                };
                match member {
                    "abs" => Function::Abs,
                    "ceil" => Function::Ceil,
                    "floor" => Function::Floor,
                    "max" => Function::Max,
                    "min" => Function::Min,
                    "round" => Function::Round,
                    "trunc" => Function::Trunc,
                    _ => {
                        return Err(self.error(format_args!("`Math.{member}` is not supported")));
                    }
                }
            }
            _ => return Err(self.error(format_args!("unknown identifier `{name}`"))),
        };
        self.expect("(")?;
        let (args, depth) = self.arguments()?;
        if !matches!(function, Function::Max | Function::Min) && args.len() != 1 {
            return Err(self.error("expected one argument"));
        }
        self.node(Expr::Call(function, args), depth)
    }

    fn number(&mut self) -> Result<f64, String> {
        let bytes = self.rest().as_bytes();
        let digits = |from: usize| {
            bytes[from..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count()
        };
        let integer = digits(0);
        let mut end = integer;
        if bytes.get(end) == Some(&b'.') {
            let fraction = digits(end + 1);
            end += 1 + fraction;
            if integer + fraction == 0 {
                return Err(self.error("unexpected `.`"));
            }
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = digits(end + 1 + sign);
            if exponent > 0 {
                end += 1 + sign + exponent;
            }
        }
        // `010` is octal in JavaScript; `0x10`, `1_000`, `10n` and `3px` run on.
        let legacy_octal = integer > 1 && bytes[0] == b'0';
        let text = &self.rest()[..end];
        if legacy_octal || self.rest()[end..].starts_with(is_identifier_part) {
            return Err(self.error("unsupported number"));
        }
        let number = text.parse().map_err(|_| self.error("unsupported number"))?;
        self.pos += end;
        Ok(number)
    }

    /// The template after its opening quote, through the closing one.
    fn template(&mut self) -> Result<Node, String> {
        let mut parts = Vec::new();
        let mut depth = 0;
        loop {
            let text = self.text('`')?;
            if !text.is_empty() {
                parts.push(Expr::Literal(Value::Str(text)));
            }
            if self.rest().starts_with('`') {
                self.pos += 1;
                return self.node(Expr::Template(parts), depth.max(1));
            }
            self.pos += 2; // `${`
            let node = self.expression()?;
            depth = depth.max(node.depth);
            parts.push(node.expr);
            self.expect("}")?;
        }
    }

    /// The characters up to `quote`, or up to `${` in a template; stops before either.
    fn text(&mut self, quote: char) -> Result<String, String> {
        let mut text = String::new();
        loop {
            let c = self
                .peek()
                .ok_or_else(|| self.error("unterminated string"))?;
            if c == quote || (quote == '`' && self.rest().starts_with("${")) {
                return Ok(text);
            }
            self.pos += c.len_utf8();
            match c {
                '\\' => text.extend(self.escape()?),
                '\n' | '\r' if quote != '`' => return Err(self.error("unterminated string")),
                // A template reads every line break as `\n`.
                '\r' => {
                    if self.peek() != Some('\n') {
                        text.push('\n');
                    }
                }
                _ => text.push(c),
            }
        }
    }

    /// The character an escape after `\` stands for; none for a line continuation.
    fn escape(&mut self) -> Result<Option<char>, String> {
        let c = self
            .peek()
            .ok_or_else(|| self.error("unterminated string"))?;
        self.pos += c.len_utf8();
        Ok(Some(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'v' => '\u{b}',
            '0' if !self.rest().starts_with(|c: char| c.is_ascii_digit()) => '\0',
            '0'..='9' => return Err(self.error("unsupported escape")),
            'x' => {
                let code = self.hex(2)?;
                self.character(code)?
            }
            'u' if self.rest().starts_with('{') => {
                self.pos += 1;
                let digits = self.rest().find('}').unwrap_or(0);
                let code = self.hex(digits)?;
                self.pos += 1;
                self.character(code)?
            }
            'u' => {
                let high = self.hex(4)?;
                if (0xD800..0xDC00).contains(&high) && self.rest().starts_with("\\u") {
                    self.pos += 2;
                    let low = self.hex(4)?;
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(self.error("unsupported escape"));
                    }
                    self.character(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))?
                } else {
                    self.character(high)?
                }
            }
            '\r' => {
                if self.peek() == Some('\n') {
                    self.pos += 1;
                }
                return Ok(None);
            }
            c if is_line_break(c) => return Ok(None),
            c => c,
        }))
    }

    fn hex(&mut self, digits: usize) -> Result<u32, String> {
        let text = self.rest().get(..digits).unwrap_or_default();
        if text.is_empty() || text.len() > 8 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(self.error("unsupported escape"));
        }
        self.pos += digits;
        u32::from_str_radix(text, 16).map_err(|_| self.error("unsupported escape"))
    }

    /// A lone surrogate, which a JavaScript string can hold, is not a `char`.
    fn character(&self, code: u32) -> Result<char, String> {
        char::from_u32(code).ok_or_else(|| self.error("unsupported escape"))
    }
}

/// Words that cannot name a parameter.
const RESERVED: [&str; 41] = [
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "async",
];

fn is_js_space(c: char) -> bool {
    // U+0085 is white space in Unicode but not in JavaScript, U+FEFF the reverse.
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_identifier_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn is_identifier_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

fn eval(expr: &Expr, param: &Value) -> Result<Value, String> {
    Ok(match expr {
        Expr::Literal(value) => value.clone(),
        Expr::Param => param.clone(),
        Expr::Unary(op, operand) => {
            let value = eval(operand, param)?;
            match op {
                UnaryOp::Neg => Value::Num(-value.to_number()),
                UnaryOp::Plus => Value::Num(value.to_number()),
                UnaryOp::Not => Value::Bool(!value.is_truthy()),
            }
        }
        Expr::Binary(op, left, right) => {
            let left = eval(left, param)?;
            match op {
                BinaryOp::Or if left.is_truthy() => return Ok(left),
                BinaryOp::And if !left.is_truthy() => return Ok(left),
                _ => {}
            }
            binary(*op, left, eval(right, param)?)?
        }
        Expr::Conditional(parts) => {
            let [condition, yes, no] = &**parts;
            let taken = if eval(condition, param)?.is_truthy() {
                yes
            } else {
                no
            };
            eval(taken, param)?
        }
        Expr::Template(parts) => {
            let mut text = String::new();
            for part in parts {
                let part = eval(part, param)?.into_string();
                check_length(text.len() + part.len())?;
                text.push_str(&part);
            }
            Value::Str(text)
        }
        Expr::Call(function, args) => {
            let args = args
                .iter()
                .map(|arg| eval(arg, param))
                .collect::<Result<Vec<_>, _>>()?;
            call(*function, args)
        }
        Expr::Method(method, receiver, args) => {
            let receiver = eval(receiver, param)?;
            let arg = args.first().map(|arg| eval(arg, param)).transpose()?;
            call_method(*method, receiver, arg)?
        }
    })
}

fn binary(op: BinaryOp, left: Value, right: Value) -> Result<Value, String> {
    let ordering =
        |accept: fn(Ordering) -> bool| Value::Bool(left.compare(&right).is_some_and(accept));
    let arithmetic =
        |apply: fn(f64, f64) -> f64| Value::Num(apply(left.to_number(), right.to_number()));
    Ok(match op {
        BinaryOp::Or | BinaryOp::And => right,
        BinaryOp::StrictEq => Value::Bool(left.strictly_equals(&right)),
        BinaryOp::StrictNe => Value::Bool(!left.strictly_equals(&right)),
        BinaryOp::Eq => Value::Bool(left.loosely_equals(&right)),
        BinaryOp::Ne => Value::Bool(!left.loosely_equals(&right)),
        BinaryOp::Lt => ordering(Ordering::is_lt),
        BinaryOp::Gt => ordering(Ordering::is_gt),
        BinaryOp::Le => ordering(Ordering::is_le),
        BinaryOp::Ge => ordering(Ordering::is_ge),
        BinaryOp::Add if matches!(left, Value::Str(_)) || matches!(right, Value::Str(_)) => {
            let mut text = left.into_string();
            let right = right.into_string();
            check_length(text.len() + right.len())?;
            text.push_str(&right);
            Value::Str(text)
        }
        BinaryOp::Add => arithmetic(|a, b| a + b),
        BinaryOp::Sub => arithmetic(|a, b| a - b),
        BinaryOp::Mul => arithmetic(|a, b| a * b),
        BinaryOp::Div => arithmetic(|a, b| a / b),
        BinaryOp::Rem => arithmetic(|a, b| a % b),
    })
}

fn call(function: Function, mut args: Vec<Value>) -> Value {
    if function == Function::String {
        return Value::Str(args.pop().map(Value::into_string).unwrap_or_default());
    }
    let mut numbers = args.iter().map(Value::to_number);
    let mut first = |apply: fn(f64) -> f64| apply(numbers.next().unwrap_or(f64::NAN));
    Value::Num(match function {
        Function::Abs => first(f64::abs),
        Function::Ceil => first(f64::ceil),
        Function::Floor => first(f64::floor),
        Function::Trunc => first(f64::trunc),
        // JavaScript keeps the sign of a value that rounds to zero.
        Function::Round => first(|x| {
            let rounded = js_round(x);
            if rounded == 0.0 {
                rounded.copysign(x)
            } else {
                rounded
            }
        }),
        Function::Max => numbers.fold(f64::NEG_INFINITY, |a, b| extreme(a, b, a > b, false)),
        Function::Min => numbers.fold(f64::INFINITY, |a, b| extreme(a, b, a < b, true)),
        Function::Number | Function::String => first(|x| x),
    })
}

/// `Math.max` / `Math.min` of two numbers: NaN wins, and -0 is below 0.
fn extreme(a: f64, b: f64, keep: bool, prefer_negative: bool) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() == prefer_negative {
            a
        } else {
            b
        }
    } else if keep {
        a
    } else {
        b
    }
}

fn call_method(method: Method, receiver: Value, arg: Option<Value>) -> Result<Value, String> {
    let text = match (method, receiver) {
        (_, Value::Null) => return Err("cannot call a method of null".to_owned()),
        (Method::Fixed, Value::Num(x)) => {
            let digits = arg.map_or(0.0, |arg| arg.to_number());
            let digits = if digits.is_nan() { 0.0 } else { digits.trunc() };
            if !(0.0..=MAX_FIXED_DIGITS).contains(&digits) {
                return Err(format!("`toFixed` takes 0 to {MAX_FIXED_DIGITS} digits"));
            }
            let sign = if x < 0.0 { "-" } else { "" };
            // Far below the last digit; spares spelling out hundreds of digits.
            let magnitude = if x.abs() < 1e-30 { 0.0 } else { x.abs() };
            format!("{sign}{}", to_fixed(magnitude, digits as usize))
        }
        (Method::Fixed, _) => return Err("`toFixed` needs a number".to_owned()),
        (Method::LocaleText, Value::Num(x)) => to_locale_string(x),
        (Method::LocaleText | Method::Text, other) => other.into_string(),
    };
    Ok(Value::Str(text))
}

#[cfg(test)]
#[path = "jsexpr_tests.rs"]
mod tests;
