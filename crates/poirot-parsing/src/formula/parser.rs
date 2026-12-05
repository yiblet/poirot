//! Pratt parser with nesting limits and source spans for function calls.
use super::parse_reason_error::ParseReasonError;
use super::references::{array_constant, cell_reference, partial_reference, range_pair};
use super::tokens::{identifier, number_token, quoted_token, sheet_span_prefix, whitespace};
use crate::formula::{
    BinaryOp, Expr, FormulaParsePolicy, FormulaSpan, FunctionInvocation, ParseError, ParsedFormula,
    SheetSpanReference, UnaryOp,
};
use nom::{Parser as NomParser, character::complete::char as token_char};

/// Parse a formula with supplied limits, retaining its source and byte spans.
///
/// Limits may be reduced from their defaults, but not increased.
pub fn parse_formula_with_policy(
    input: &str,
    policy: FormulaParsePolicy,
) -> Result<ParsedFormula, ParseError> {
    let (expression, mut parser) = parse::<true>(input, policy)?;
    parser
        .function_invocations
        .sort_by_key(|call| call.name_span.start);
    Ok(ParsedFormula {
        source: input.into(),
        expression,
        spans: parser.spans,
        function_invocations: parser.function_invocations,
        policy,
    })
}

/// Parse a formula into an expression under supplied limits.
/// Error locations use byte offsets in the original input.
pub fn parse_expression_with_policy(
    input: &str,
    policy: FormulaParsePolicy,
) -> Result<Expr, ParseError> {
    parse::<false>(input, policy).map(|(expression, _)| expression)
}

fn parse<const METADATA: bool>(
    input: &str,
    policy: FormulaParsePolicy,
) -> Result<(Expr, Parser<'_, METADATA>), ParseError> {
    let defaults = FormulaParsePolicy::default();
    if policy.max_expressions == 0
        || policy.max_depth == 0
        || policy.max_rows == 0
        || policy.max_columns == 0
        || policy.max_expressions > defaults.max_expressions
        || policy.max_depth > defaults.max_depth
        || policy.max_rows > defaults.max_rows
        || policy.max_columns > defaults.max_columns
    {
        return Err(ParseError {
            position: 0,
            reason: ParseReasonError::InvalidPolicy { policy },
        });
    }
    let mut parser = Parser {
        input,
        pos: 0,
        depth: 0,
        expressions: 0,
        policy,
        spans: Vec::new(),
        function_invocations: Vec::new(),
    };
    parser.space();
    parser.take('=');
    let result = parser.expression(0, true)?;
    parser.space();
    if parser.pos != input.len() {
        return parser.fail(ParseReasonError::TrailingInput);
    }
    if policy.max_rows != defaults.max_rows || policy.max_columns != defaults.max_columns {
        let mut pending = vec![&result];
        while let Some(expr) = pending.pop() {
            let exceeds = match expr {
                Expr::Cell(c) => c.row >= policy.max_rows || c.column >= policy.max_columns,
                Expr::SheetSpan(span) => std::iter::once(&span.start)
                    .chain(span.end.iter())
                    .any(|c| c.row >= policy.max_rows || c.column >= policy.max_columns),
                Expr::Column { column, .. } => *column >= policy.max_columns,
                Expr::Row { row, .. } => *row >= policy.max_rows,
                Expr::Unary { operand, .. } => {
                    pending.push(operand);
                    false
                }
                Expr::Binary { left, right, .. } => {
                    pending.extend([left.as_ref(), right.as_ref()]);
                    false
                }
                Expr::Function { args, .. } => {
                    pending.extend(args);
                    false
                }
                Expr::Invoke { callee, args } => {
                    pending.push(callee);
                    pending.extend(args);
                    false
                }
                Expr::Array(rows) => {
                    pending.extend(rows.iter().flatten());
                    false
                }
                _ => false,
            };
            if exceeds {
                return Err(ParseError {
                    position: 0,
                    reason: ParseReasonError::ConfiguredGrid {
                        max_rows: policy.max_rows,
                        max_columns: policy.max_columns,
                    },
                });
            }
        }
    }
    Ok((result, parser))
}
/// Parse an expression, optionally beginning with `=`. Positions are UTF-8 byte offsets.
pub fn parse_formula(input: &str) -> Result<Expr, ParseError> {
    parse_expression_with_policy(input, FormulaParsePolicy::default())
}
/// Stateful syntax cursor carrying parser limits, source spans, and nesting counters.
struct Parser<'a, const METADATA: bool> {
    input: &'a str,
    pos: usize,
    depth: usize,
    expressions: usize,
    policy: FormulaParsePolicy,
    spans: Vec<FormulaSpan>,
    function_invocations: Vec<FunctionInvocation>,
}
impl<const METADATA: bool> Parser<'_, METADATA> {
    fn fail<T>(&self, reason: ParseReasonError) -> Result<T, ParseError> {
        Err(ParseError {
            position: self.pos,
            reason,
        })
    }
    fn peek(&self) -> Option<char> {
        self.input.get(self.pos..)?.chars().next()
    }
    /// Recognize an explicit qualifier using the existing unquoted-name grammar.
    fn starts_unquoted_sheet(&self) -> bool {
        self.input
            .get(self.pos..)
            .is_some_and(|input| identifier(input).is_ok_and(|(rest, _)| rest.starts_with('!')))
    }
    fn tail(&self) -> Result<&str, ParseError> {
        self.input.get(self.pos..).ok_or(ParseError {
            position: self.pos,
            reason: ParseReasonError::InvalidCursor,
        })
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }
    fn take(&mut self, c: char) -> bool {
        let Some(input) = self.input.get(self.pos..) else {
            return false;
        };
        match token_char::<_, nom::error::Error<_>>(c).parse(input) {
            Ok((rest, _)) => {
                self.pos = self.input.len() - rest.len();
                true
            }
            Err(_) => false,
        }
    }
    fn space(&mut self) -> bool {
        let start = self.pos;
        let Some(input) = self.input.get(self.pos..) else {
            return false;
        };
        let Ok((rest, _)) = whitespace(input) else {
            return false;
        };
        self.pos = self.input.len() - rest.len();
        self.pos != start
    }
    fn expect(&mut self, c: char) -> Result<(), ParseError> {
        self.space();
        if self.take(c) {
            Ok(())
        } else {
            self.fail(ParseReasonError::ExpectedCharacter { expected: c })
        }
    }
    fn admit_expression(&mut self) -> Result<(), ParseError> {
        // This is a resource bound, independent of Excel's language restrictions.
        if self.expressions >= self.policy.max_expressions {
            return self.fail(ParseReasonError::ExpressionLimit {
                limit: self.policy.max_expressions,
                admitted: self.expressions,
            });
        }
        self.expressions += 1;
        Ok(())
    }
    fn expression(&mut self, min: u8, union: bool) -> Result<Expr, ParseError> {
        self.expression_context(min, union, false)
    }
    fn expression_context(
        &mut self,
        min: u8,
        union: bool,
        range_rhs: bool,
    ) -> Result<Expr, ParseError> {
        self.admit_expression()?;
        if self.depth >= self.policy.max_depth {
            return self.fail(ParseReasonError::NestingLimit {
                limit: self.policy.max_depth,
                depth: self.depth,
            });
        }
        let start = if METADATA {
            self.input
                .len()
                .checked_sub(self.tail()?.trim_start().len())
                .ok_or(ParseError {
                    position: self.pos,
                    reason: ParseReasonError::InvalidCursor,
                })?
        } else {
            0
        };
        self.depth += 1;
        let invocation_checkpoint = self.function_invocations.len();
        let result = self.expression_inner(min, union, range_rhs);
        self.depth -= 1;
        if METADATA {
            if result.is_ok() {
                self.spans.push(FormulaSpan {
                    start,
                    end: self.pos,
                });
            } else {
                self.function_invocations.truncate(invocation_checkpoint);
            }
        }
        result
    }
    fn expression_inner(
        &mut self,
        min: u8,
        union: bool,
        range_rhs: bool,
    ) -> Result<Expr, ParseError> {
        self.space();
        let grouped_callee = self.peek() == Some('(');
        let mut left = if self.take('+') {
            Expr::Unary {
                op: UnaryOp::Plus,
                operand: Box::new(self.expression(8, union)?),
            }
        } else if self.take('-') {
            Expr::Unary {
                op: UnaryOp::Minus,
                operand: Box::new(self.expression(8, union)?),
            }
        } else if self.take('@') {
            Expr::Unary {
                op: UnaryOp::ImplicitIntersection,
                // Include range operands, but leave arithmetic to the outer expression.
                operand: Box::new(self.expression(8, union)?),
            }
        } else {
            self.atom(range_rhs)?
        };
        let mut postfix =
            grouped_callee || matches!(left, Expr::Function { .. } | Expr::Invoke { .. });
        loop {
            if postfix && min <= 11 && self.peek() == Some('(') {
                self.bump();
                self.admit_expression()?;
                left = Expr::Invoke {
                    callee: Box::new(left),
                    args: self.arguments()?,
                };
                continue;
            }
            let operator_start = self.pos;
            let whitespace = self.space();
            if self.peek() == Some('#') && min <= 10 {
                self.bump();
                postfix = false;
                left = Expr::Unary {
                    op: UnaryOp::SpillRange,
                    operand: Box::new(left),
                };
                continue;
            }
            if self.peek() == Some('%') && min <= 8 {
                self.bump();
                postfix = false;
                left = Expr::Unary {
                    op: UnaryOp::Percent,
                    operand: Box::new(left),
                };
                continue;
            }
            let tail = self.tail()?;
            let operator = [
                ("<=", BinaryOp::LessEqual, BinaryOp::LessEqual.precedence()),
                (
                    ">=",
                    BinaryOp::GreaterEqual,
                    BinaryOp::GreaterEqual.precedence(),
                ),
                ("<>", BinaryOp::NotEqual, BinaryOp::NotEqual.precedence()),
                ("=", BinaryOp::Equal, BinaryOp::Equal.precedence()),
                ("<", BinaryOp::Less, BinaryOp::Less.precedence()),
                (">", BinaryOp::Greater, BinaryOp::Greater.precedence()),
                ("&", BinaryOp::Concat, BinaryOp::Concat.precedence()),
                ("+", BinaryOp::Add, BinaryOp::Add.precedence()),
                ("-", BinaryOp::Subtract, BinaryOp::Subtract.precedence()),
                ("*", BinaryOp::Multiply, BinaryOp::Multiply.precedence()),
                ("/", BinaryOp::Divide, BinaryOp::Divide.precedence()),
                ("^", BinaryOp::Power, BinaryOp::Power.precedence()),
                (":", BinaryOp::Range, BinaryOp::Range.precedence()),
                (",", BinaryOp::Union, BinaryOp::Union.precedence()),
            ]
            .into_iter()
            .find(|(text, op, _)| tail.starts_with(text) && (*op != BinaryOp::Union || union));
            let (op, precedence, length) = if let Some((text, op, precedence)) = operator {
                (op, precedence, text.len())
            } else if whitespace
                && (self.peek().is_some_and(|c| {
                    c.is_alphabetic() || matches!(c, '(' | '$' | '\'' | '_' | '\\')
                }) || self.starts_unquoted_sheet())
            {
                (
                    BinaryOp::Intersection,
                    BinaryOp::Intersection.precedence(),
                    0,
                )
            } else {
                self.pos = operator_start;
                break;
            };
            if precedence < min {
                self.pos = operator_start;
                break;
            }
            self.pos += length;
            let mut right =
                self.expression_context(precedence + 1, union, op == BinaryOp::Range)?;
            if op == BinaryOp::Range {
                (left, right) = range_pair(left, right).map_err(|reason| ParseError {
                    position: self.pos,
                    reason,
                })?;
            }
            postfix = false;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }
    fn quoted(&mut self, quote: char) -> Result<String, ParseError> {
        self.space();
        match quoted_token(self.tail()?, quote) {
            Ok((rest, value)) => {
                self.pos = self.input.len() - rest.len();
                Ok(value)
            }
            Err(_) => {
                self.pos = self.input.len();
                self.fail(ParseReasonError::UnterminatedQuote)
            }
        }
    }
    fn atom(&mut self, range_rhs: bool) -> Result<Expr, ParseError> {
        self.space();
        // A direct colon RHS starts with a cell in A1:B2:Sheet!C3.
        // Bare B2:Sheet!C3 remains a 3D atom; quoting or parentheses also
        // retain that interpretation. Decide before consuming any prefix.
        if let Ok((rest, (first_sheet, last_sheet))) = sheet_span_prefix(self.tail()?)
            && (!range_rhs
                || self.peek() == Some('\'')
                || !matches!(cell_reference(&first_sheet, None), Ok(Some(_))))
        {
            self.pos = self.input.len() - rest.len();
            if [&first_sheet, &last_sheet]
                .iter()
                .any(|name| name.contains(['[', ']']))
            {
                return self.fail(ParseReasonError::ExternalSheetSpan);
            }
            let start = self.span_endpoint()?;
            let end = if self.take(':') {
                Some(self.span_endpoint()?)
            } else {
                None
            };
            let (start, end) =
                super::references::sheet_span_bounds(start, end).map_err(|reason| ParseError {
                    position: self.pos,
                    reason,
                })?;
            return Ok(Expr::SheetSpan(SheetSpanReference {
                first_sheet,
                last_sheet,
                start,
                end,
            }));
        }
        if self.peek() == Some('"') {
            return self.quoted('"').map(Expr::String);
        }
        if self.take('(') {
            let expression = self.expression(0, true)?;
            self.expect(')')?;
            return Ok(expression);
        }
        if self.take('{') {
            return self.array();
        }
        if self.peek() == Some('[')
            && let Some((rest, reference)) =
                super::table_reference::TableReference::parse(None, self.tail()?)
        {
            self.pos = self.input.len() - rest.len();
            return Ok(Expr::Table(reference));
        }
        if self.take('#') {
            let start = self.pos - 1;
            for error in [
                "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#NULL!", "#N/A", "#SPILL!",
                "#CALC!",
            ] {
                if self
                    .input
                    .get(start..)
                    .ok_or(ParseError {
                        position: start,
                        reason: ParseReasonError::InvalidCursor,
                    })?
                    .to_ascii_uppercase()
                    .starts_with(error)
                {
                    self.pos = start + error.len();
                    return Ok(Expr::Error(error.into()));
                }
            }
            return self.fail(ParseReasonError::UnknownErrorLiteral);
        }
        if self.peek() == Some('\'') {
            let sheet = self.quoted('\'')?;
            self.expect('!')?;
            return self.reference(Some(sheet));
        }
        let start = self.pos;
        if self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            // Explicit sheet qualification takes priority over a numeric prefix,
            // including exponent-shaped names. Without '!', retain number syntax.
            if self.starts_unquoted_sheet() {
                return self.reference(None);
            }
            let (rest, number) = number_token(self.input.get(start..).ok_or({
                ParseError {
                    position: start,
                    reason: ParseReasonError::InvalidCursor,
                }
            })?)
            .map_err(|error| {
                let offset = match error {
                    nom::Err::Error(e) | nom::Err::Failure(e) => self.input.len() - e.input.len(),
                    nom::Err::Incomplete(_) => start,
                };
                ParseError {
                    position: offset,
                    reason: ParseReasonError::InvalidNumber,
                }
            })?;
            self.pos = self.input.len() - rest.len();
            if !number.is_finite() {
                return self.fail(ParseReasonError::NonfiniteNumber);
            }
            return Ok(Expr::Number(number));
        }
        self.reference(None)
    }
    fn arguments(&mut self) -> Result<Vec<Expr>, ParseError> {
        let mut args = Vec::new();
        self.space();
        if !self.take(')') {
            loop {
                self.space();
                if matches!(self.peek(), Some(',') | Some(')')) {
                    self.admit_expression()?;
                    args.push(Expr::Missing);
                } else {
                    args.push(self.expression(1, false)?);
                }
                self.space();
                if self.take(')') {
                    break;
                }
                self.expect(',')?;
            }
        }
        Ok(args)
    }

    fn table_reference(&mut self, table: Option<String>) -> Result<Expr, ParseError> {
        let (rest, reference) = super::table_reference::TableReference::parse(table, self.tail()?)
            .ok_or(ParseError {
                position: self.pos,
                reason: ParseReasonError::InvalidTableReference,
            })?;
        self.pos = self.input.len() - rest.len();
        Ok(Expr::Table(reference))
    }

    fn reference(&mut self, sheet: Option<String>) -> Result<Expr, ParseError> {
        let start = self.pos;
        let (rest, text) = identifier(self.input.get(start..).ok_or(ParseError {
            position: start,
            reason: ParseReasonError::InvalidCursor,
        })?)
        .map_err(|_| ParseError {
            position: start,
            reason: ParseReasonError::ExpectedExpression,
        })?;
        self.pos = self.input.len() - rest.len();
        if self.take('!') {
            if sheet.is_some() {
                return self.fail(ParseReasonError::RepeatedQualifier);
            }
            return self.reference(Some(text.to_owned()));
        }
        if self.peek() == Some('[') && sheet.is_none() && !text.contains('$') {
            return self.table_reference(Some(text.to_owned()));
        }
        let saved = self.pos;
        self.space();
        // POI FormulaParser::isValidCellReference gives in-grid cells priority
        // over unknown function spellings. Only registered built-ins (LOG10)
        // use '(' lookahead to override that priority. Retain whitespace for
        // the outer intersection grammar, e.g. A1 (A2).
        if self.peek() == Some('(')
            && let Ok(Some(cell)) = cell_reference(text, sheet.clone())
            && crate::formula::reference_classes::return_class_insensitive(text).is_none()
        {
            self.pos = saved;
            return Ok(Expr::Cell(cell));
        }
        if self.take('(') {
            if text.contains('$') {
                return self.fail(ParseReasonError::InvalidFunctionName);
            }
            let args = self.arguments()?;
            if let Some(sheet) = sheet {
                return Ok(Expr::Invoke {
                    callee: Box::new(Expr::QualifiedName {
                        sheet,
                        name: text.to_owned(),
                    }),
                    args,
                });
            }
            if METADATA {
                // Failed outer expressions discard these entries at their checkpoint.
                self.function_invocations.push(FunctionInvocation {
                    name_span: FormulaSpan { start, end: saved },
                    expression_span: FormulaSpan {
                        start,
                        end: self.pos,
                    },
                    argument_count: args.len(),
                });
            }
            return Ok(Expr::Function {
                // Keep stored namespace and lexical call spellings available to export.
                name: if text.get(..6).is_some_and(|prefix| {
                    prefix.eq_ignore_ascii_case("_xlfn.") || prefix.eq_ignore_ascii_case("_xlpm.")
                }) {
                    text.to_owned()
                } else {
                    text.to_uppercase()
                }
                .into(),
                args,
            });
        }
        self.pos = saved;
        if let Some(cell) = cell_reference(text, sheet.clone()).map_err(|mut error| {
            error.position = start;
            error
        })? {
            return Ok(Expr::Cell(cell));
        }
        if text.contains('$') {
            return partial_reference(text, sheet).ok_or(ParseError {
                position: start,
                reason: ParseReasonError::InvalidAbsoluteReference,
            });
        }
        if let Some(sheet) = sheet {
            // A bare column-shaped identifier can also be a defined name.
            // Only range grammar turns it into a whole-column endpoint.
            if text.bytes().all(|c| c.is_ascii_digit()) {
                return partial_reference(text, Some(sheet)).ok_or(ParseError {
                    position: start,
                    reason: ParseReasonError::InvalidSheetReference,
                });
            }
            return Ok(Expr::QualifiedName {
                sheet,
                name: text.to_owned(),
            });
        }
        if text.eq_ignore_ascii_case("TRUE") {
            return Ok(Expr::Bool(true));
        }
        if text.eq_ignore_ascii_case("FALSE") {
            return Ok(Expr::Bool(false));
        }
        Ok(Expr::Name(text.to_owned()))
    }
    fn span_endpoint(&mut self) -> Result<Expr, ParseError> {
        let start = self.pos;
        let (rest, text) = identifier(self.input.get(start..).ok_or(ParseError {
            position: start,
            reason: ParseReasonError::InvalidCursor,
        })?)
        .map_err(|_| ParseError {
            position: start,
            reason: ParseReasonError::ExpectedSpanCell,
        })?;
        self.pos = self.input.len() - rest.len();
        if let Some(cell) = cell_reference(text, None)? {
            return Ok(Expr::Cell(cell));
        }
        partial_reference(text, None).ok_or(ParseError {
            position: start,
            reason: ParseReasonError::UnboundedSpanReference,
        })
    }
    fn array(&mut self) -> Result<Expr, ParseError> {
        let mut rows: Vec<Vec<Expr>> = Vec::new();
        let mut row = Vec::new();
        loop {
            let value = self.expression(1, false)?;
            if !array_constant(&value) {
                return self.fail(ParseReasonError::NonconstantArray);
            }
            row.push(value);
            self.space();
            if self.take(',') {
                continue;
            }
            // SAFETY: The short-circuit condition checks rows is nonempty before reading its first row.
            if !rows.is_empty() && rows[0].len() != row.len() {
                return self.fail(ParseReasonError::RaggedArray);
            }
            rows.push(row);
            row = Vec::new();
            if self.take('}') {
                break;
            }
            self.expect(';')?;
        }
        Ok(Expr::Array(rows))
    }
}

#[cfg(test)]
#[path = "function_invocation_tests.rs"]
mod function_invocation_tests;
#[cfg(test)]
#[path = "missing_argument_policy_tests.rs"]
mod missing_argument_policy_tests;
