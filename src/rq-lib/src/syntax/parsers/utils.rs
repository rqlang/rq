use crate::syntax::{
    error::SyntaxError,
    keywords::{
        KW_AUTH, KW_ENV, KW_EP, KW_IMPORT, KW_LET, KW_PROTECTED, KW_RQ, PUNC_COLON, PUNC_COMMA,
        PUNC_DOLLAR, PUNC_DOT, PUNC_LBRACKET, PUNC_LPAREN, PUNC_RBRACE, PUNC_RBRACKET, PUNC_RPAREN,
    },
    reader::{expect, make_error, TokenReader},
    token::TokenType,
    types::{ParameterSlot, SlotBinding, SlotValue},
    variable_context::VariableValue,
};

pub fn peek_slot_value(r: &TokenReader) -> Option<SlotValue> {
    let token = r.cur()?;
    if token.token_type != TokenType::Identifier {
        return None;
    }
    let name = token.value.clone();
    if !crate::syntax::functions::is_known_namespace(&name) {
        return Some(SlotValue::Variable(name));
    }
    match peek_function_name(r, &name) {
        Some(full_name) => Some(SlotValue::Function(full_name)),
        None => Some(SlotValue::Variable(name)),
    }
}

fn peek_function_name(r: &TokenReader, namespace: &str) -> Option<String> {
    let mut offset = 1;
    while let Some(next) = r.peek(offset) {
        if is_ignorable(next) {
            offset += 1;
            continue;
        }
        if !(next.token_type == TokenType::Punctuation && next.value == PUNC_DOT) {
            return None;
        }
        offset += 1;
        break;
    }
    while let Some(after) = r.peek(offset) {
        if is_ignorable(after) {
            offset += 1;
            continue;
        }
        if after.token_type == TokenType::Identifier {
            return Some(format!("{namespace}.{}", after.value));
        }
        return None;
    }
    None
}

fn is_ignorable(token: &crate::syntax::token::Token) -> bool {
    matches!(
        token.token_type,
        TokenType::Whitespace | TokenType::Newline | TokenType::Comment
    )
}

pub fn parse_system_function(
    r: &mut TokenReader,
    namespace: &str,
) -> Result<VariableValue, SyntaxError> {
    let func_tok = expect(
        r,
        |t| matches!(t.token_type, TokenType::Identifier),
        "Expected identifier",
    )?;
    let func_name = func_tok.value.clone();

    // Validate that the function exists and validate arguments
    let func = crate::syntax::functions::get_function(namespace, &func_name).ok_or_else(|| {
        r.create_error_with_file(
            format!("Unknown function: {namespace}.{func_name}"),
            func_tok.span.clone(),
        )
    })?;

    r.advance();
    r.skip_ignorable();
    expect(
        r,
        |t| t.token_type == TokenType::Punctuation && t.value == PUNC_LPAREN,
        format!("Expected '{PUNC_LPAREN}'"),
    )?;
    r.advance();
    r.skip_ignorable();

    let mut args = Vec::new();
    loop {
        if let Some(t) = r.cur() {
            if t.token_type == TokenType::Punctuation && t.value == PUNC_RPAREN {
                r.advance();
                break;
            }
            if t.token_type == TokenType::String {
                let raw = &t.value[1..t.value.len() - 1];
                let arg = unescape_string(&normalize_multiline_string(raw, " "));
                args.push(arg);
                r.advance();
                r.skip_ignorable();
                if let Some(comma) = r.cur() {
                    if comma.token_type == TokenType::Punctuation && comma.value == PUNC_COMMA {
                        r.advance();
                        r.skip_ignorable();
                    }
                }
            } else if t.token_type == TokenType::Identifier {
                let var_name = t.value.clone();
                args.push(format!("{{{{{var_name}}}}}"));
                r.advance();
                r.skip_ignorable();
                if let Some(comma) = r.cur() {
                    if comma.token_type == TokenType::Punctuation && comma.value == PUNC_COMMA {
                        r.advance();
                        r.skip_ignorable();
                    }
                }
            } else {
                return Err(r.create_error_no_file(
                    "Expected string literal or variable name".into(),
                    t.span.clone(),
                ));
            }
        } else {
            return Err(r.create_error(
                "Unexpected end of input in system function call".into(),
                r.source.len()..r.source.len(),
            ));
        }
    }

    func.validate_args(&args)
        .map_err(|msg| r.create_error_with_file(msg, func_tok.span.clone()))?;

    Ok(VariableValue::SystemFunction {
        name: format!("{namespace}.{func_name}"),
        args,
    })
}

pub(crate) fn unescape_string(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => result.push('"'),
                Some('\'') => result.push('\''),
                Some('\\') => result.push('\\'),
                Some('n') => result.push('\n'),
                Some('t') => result.push('\t'),
                Some('r') => result.push('\r'),
                Some(other) => {
                    result.push('\\');
                    result.push(other);
                }
                None => result.push('\\'),
            }
        } else {
            result.push(c);
        }
    }
    result
}

pub fn normalize_multiline_string(s: &str, separator: &str) -> String {
    if !s.contains('\n') {
        return s.to_string();
    }

    let mut result = String::new();
    let parts: Vec<&str> = s.split('\n').collect();

    for (i, part) in parts.iter().enumerate() {
        let trimmed = if i > 0 { part.trim_start() } else { *part };

        let clean_part = trimmed.trim_end_matches('\r');

        if i > 0 {
            result.push_str(separator);
        }
        result.push_str(clean_part);
    }
    result
}

pub fn parse_string_value(
    r: &mut TokenReader,
    separator: &str,
    slot: ParameterSlot,
) -> Result<String, SyntaxError> {
    if let Some(t) = r.cur() {
        match t.token_type {
            TokenType::String => {
                let raw = &t.value[1..t.value.len() - 1];
                let value = unescape_string(&normalize_multiline_string(raw, separator));
                r.advance();
                Ok(value)
            }
            TokenType::Identifier => {
                let ident = t.value.clone();
                if crate::syntax::functions::is_known_namespace(&ident) {
                    let saved = r.idx;
                    r.advance();
                    r.skip_ignorable();
                    if let Some(dot) = r.cur() {
                        if dot.token_type == TokenType::Punctuation && dot.value == "." {
                            r.advance();
                            r.skip_ignorable();
                            let func_span = r
                                .cur()
                                .map(|t| t.span.clone())
                                .unwrap_or(r.source.len()..r.source.len());
                            let sys_func = parse_system_function(r, &ident)?;
                            if let VariableValue::SystemFunction { name, args } = sys_func {
                                let returns = crate::syntax::functions::get_function(
                                    &ident,
                                    &name[ident.len() + 1..],
                                )
                                .map(|f| f.return_type());
                                if let Some(returns) = returns {
                                    if !slot.accepts().contains(&returns) {
                                        return Err(r.create_error_no_file(
                                            format!(
                                                "{name}() returns {}; parameter '{}' expects {}",
                                                returns.label(),
                                                slot.label(),
                                                slot.expectation()
                                            ),
                                            func_span,
                                        ));
                                    }
                                }
                                let args_str = args.join("\x1F");
                                return Ok(format!("{{{{${name}\x1E{args_str}}}}}"));
                            }
                        }
                    }
                    r.idx = saved;
                }
                r.advance();
                Ok(format!("{{{{{ident}}}}}"))
            }
            _ => Err(r.create_error_no_file(
                "Expected string literal or identifier".into(),
                t.span.clone(),
            )),
        }
    } else {
        Err(r.create_error_no_file("Expected value".into(), r.source.len()..r.source.len()))
    }
}

pub fn parse_url_value(r: &mut TokenReader, allow_empty: bool) -> Result<String, SyntaxError> {
    let literal_span = r
        .cur()
        .filter(|t| t.token_type == TokenType::String)
        .map(|t| t.span.clone());
    let url = parse_string_value(r, "", ParameterSlot::Url)?;
    match literal_span {
        Some(span) if !allow_empty && url.trim().is_empty() => Err(r.create_error_no_file(
            format!("Parameter '{}' cannot be empty", ParameterSlot::Url.label()),
            span,
        )),
        _ => Ok(url),
    }
}

pub fn parse_headers_array(
    r: &mut TokenReader,
    slot_bindings: &mut Vec<SlotBinding>,
) -> Result<Vec<(String, String)>, SyntaxError> {
    expect(
        r,
        |t| t.token_type == TokenType::Punctuation && t.value == PUNC_DOLLAR,
        format!("Expected '{PUNC_DOLLAR}'"),
    )?;
    r.advance();
    r.skip_ignorable();
    expect(
        r,
        |t| t.token_type == TokenType::Punctuation && t.value == PUNC_LBRACKET,
        format!("Expected '{PUNC_LBRACKET}'"),
    )?;
    r.advance();
    let mut headers = Vec::new();
    loop {
        r.skip_ignorable();
        if let Some(ct) = r.cur() {
            if ct.token_type == TokenType::Punctuation && ct.value == PUNC_RBRACKET {
                r.advance();
                break;
            }
            if ct.token_type == TokenType::String {
                let key_raw = &ct.value[1..ct.value.len() - 1];
                let key = unescape_string(&normalize_multiline_string(key_raw, " "));
                r.advance();
                r.skip_ignorable();
                expect(
                    r,
                    |t| t.token_type == TokenType::Punctuation && t.value == PUNC_COLON,
                    format!("Expected '{PUNC_COLON}'"),
                )?;
                r.advance();
                r.skip_ignorable();
                record_binding(r, slot_bindings, ParameterSlot::HeaderValue);
                let val = parse_string_value(r, " ", ParameterSlot::HeaderValue)?;
                headers.push((key, val));
                consume_headers_entry_separator(r)?;
                continue;
            }
        }
        return Err(headers_map_entry_error(r));
    }
    Ok(headers)
}

pub fn consume_headers_entry_separator(r: &mut TokenReader) -> Result<(), SyntaxError> {
    r.skip_ignorable();
    let Some(t) = r.cur() else {
        return Ok(());
    };
    if t.token_type != TokenType::Punctuation {
        return Err(make_error(
            r,
            t,
            format!("Expected '{PUNC_COMMA}' or '{PUNC_RBRACKET}'"),
        ));
    }
    if t.value == PUNC_COMMA {
        r.advance();
        return Ok(());
    }
    if t.value == PUNC_RBRACKET {
        return Ok(());
    }
    Err(make_error(
        r,
        t,
        format!("Expected '{PUNC_COMMA}' or '{PUNC_RBRACKET}'"),
    ))
}

pub fn headers_map_entry_error(r: &TokenReader) -> SyntaxError {
    match r.cur() {
        Some(t) => r.create_error(
            format!("Expected string key or '{PUNC_RBRACKET}'"),
            t.span.clone(),
        ),
        None => r.create_error(
            format!("Expected '{PUNC_RBRACKET}'"),
            r.source.len()..r.source.len(),
        ),
    }
}

pub fn starts_top_level_statement(r: &TokenReader) -> bool {
    [KW_IMPORT, KW_LET, KW_PROTECTED, KW_AUTH]
        .iter()
        .any(|keyword| r.is_keyword(keyword))
        || [KW_ENV, KW_EP, KW_RQ]
            .iter()
            .any(|keyword| can_parse_attributed(r, keyword))
}

pub fn starts_endpoint_statement(r: &TokenReader) -> bool {
    r.is_keyword(KW_LET)
        || can_parse_attributed(r, KW_RQ)
        || r.cur()
            .is_some_and(|t| t.token_type == TokenType::Punctuation && t.value == PUNC_RBRACE)
}

pub fn can_parse_attributed(r: &TokenReader, keyword: &str) -> bool {
    if r.is_keyword(keyword) {
        return true;
    }
    if let Some(t) = r.cur() {
        if t.token_type == TokenType::Punctuation && t.value == PUNC_LBRACKET {
            let mut depth = 0;
            let mut idx = r.idx;
            while idx < r.tokens.len() {
                let tok = &r.tokens[idx];
                if tok.token_type == TokenType::Punctuation {
                    if tok.value == PUNC_LBRACKET {
                        depth += 1;
                    } else if tok.value == PUNC_RBRACKET {
                        depth -= 1;
                    }
                }

                idx += 1;

                if depth == 0 {
                    // We just closed a bracket group. Check what follows.
                    let mut lookahead = idx;
                    while lookahead < r.tokens.len() {
                        let next = &r.tokens[lookahead];
                        if matches!(
                            next.token_type,
                            TokenType::Whitespace | TokenType::Newline | TokenType::Comment
                        ) {
                            lookahead += 1;
                            continue;
                        }

                        if next.token_type == TokenType::Keyword && next.value == keyword {
                            return true;
                        }

                        if next.token_type == TokenType::Punctuation && next.value == PUNC_LBRACKET
                        {
                            // Another attribute group starting, let the main loop handle it
                            break;
                        }

                        // Something else
                        return false;
                    }
                }
            }
        }
    }
    false
}

pub fn claim_parameter_slot(
    r: &mut TokenReader,
    slots: &mut SlotTracker,
) -> Result<usize, SyntaxError> {
    if !next_parameter_is_named(r) {
        let Some(index) = slots.next_free() else {
            let span = match r.cur() {
                Some(t) => t.span.clone(),
                None => r.source.len()..r.source.len(),
            };
            return Err(r.create_error(
                format!(
                    "Too many positional parameters (max {}: {})",
                    slots.capacity(),
                    slots.names_label()
                ),
                span,
            ));
        };
        slots.claim(index);
        return Ok(index);
    }
    let name_tok = expect(
        r,
        |t| t.token_type == TokenType::Identifier,
        "Expected identifier",
    )?;
    let param_name = name_tok.value.clone();
    let name_span = name_tok.span.clone();
    let Some(index) = slots.index_of(&param_name) else {
        return Err(r.create_error(format!("Unknown parameter name: {param_name}"), name_span));
    };
    if !slots.claim(index) {
        return Err(r.create_error(format!("Duplicate parameter: {param_name}"), name_span));
    }
    r.advance();
    r.skip_ignorable();
    expect(
        r,
        |t| t.token_type == TokenType::Punctuation && t.value == PUNC_COLON,
        format!("Expected '{PUNC_COLON}'"),
    )?;
    r.advance();
    r.skip_ignorable();
    Ok(index)
}

pub fn next_parameter_is_named(r: &mut TokenReader) -> bool {
    let Some(t) = r.cur() else {
        return false;
    };
    if t.token_type != TokenType::Identifier {
        return false;
    }
    let save = r.idx;
    r.advance();
    r.skip_ignorable();
    let has_colon = r
        .cur()
        .map(|t| t.token_type == TokenType::Punctuation && t.value == PUNC_COLON)
        .unwrap_or(false);
    r.idx = save;
    has_colon
}

pub fn binding_position(r: &TokenReader) -> (usize, usize) {
    let Some(token) = r.cur() else {
        return (0, 0);
    };
    let (line_1, col_1) = r.get_line_col(token.span.start);
    (line_1.saturating_sub(1), col_1.saturating_sub(1))
}

pub fn record_binding(r: &TokenReader, slot_bindings: &mut Vec<SlotBinding>, slot: ParameterSlot) {
    let Some(value) = peek_slot_value(r) else {
        return;
    };
    let (line, character) = binding_position(r);
    slot_bindings.push(SlotBinding {
        slot,
        value,
        line,
        character,
    });
}

pub struct SlotTracker {
    names: [&'static str; 3],
    assigned: [bool; 3],
}

impl SlotTracker {
    pub fn new(names: [&'static str; 3]) -> Self {
        Self {
            names,
            assigned: [false; 3],
        }
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|slot| *slot == name)
    }

    pub fn next_free(&self) -> Option<usize> {
        self.assigned.iter().position(|assigned| !assigned)
    }

    pub fn claim(&mut self, index: usize) -> bool {
        if self.assigned[index] {
            return false;
        }
        self.assigned[index] = true;
        true
    }

    pub fn capacity(&self) -> usize {
        self.names.len()
    }

    pub fn names_label(&self) -> String {
        self.names.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescape_double_quote() {
        assert_eq!(unescape_string(r#"hello \"world\""#), r#"hello "world""#);
    }

    #[test]
    fn unescape_single_quote() {
        assert_eq!(unescape_string(r"it\'s"), "it's");
    }

    #[test]
    fn unescape_backslash() {
        assert_eq!(unescape_string(r"a\\b"), r"a\b");
    }

    #[test]
    fn unescape_newline_sequence() {
        assert_eq!(unescape_string(r"a\nb"), "a\nb");
    }

    #[test]
    fn unescape_tab_sequence() {
        assert_eq!(unescape_string(r"a\tb"), "a\tb");
    }

    #[test]
    fn unescape_carriage_return_sequence() {
        assert_eq!(unescape_string(r"a\rb"), "a\rb");
    }

    #[test]
    fn unescape_unknown_sequence_preserved() {
        assert_eq!(unescape_string(r"\x41"), r"\x41");
    }

    #[test]
    fn unescape_trailing_backslash_preserved() {
        assert_eq!(unescape_string(r"end\"), r"end\");
    }

    #[test]
    fn unescape_plain_string_unchanged() {
        assert_eq!(unescape_string("hello world"), "hello world");
    }

    #[test]
    fn unescape_multiple_sequences() {
        assert_eq!(
            unescape_string(r#"\"key\": \"value\""#),
            r#""key": "value""#
        );
    }

    #[test]
    fn unescape_header_key_with_escape() {
        assert_eq!(unescape_string(r#"X-My\"Header"#), r#"X-My"Header"#);
    }
}
