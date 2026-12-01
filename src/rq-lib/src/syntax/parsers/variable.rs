use super::{
    parse_trait::Parse,
    utils::{
        consume_headers_entry_separator, headers_map_entry_error, normalize_multiline_string,
        parse_system_function, unescape_string,
    },
};
use crate::syntax::fs::Fs;
use crate::syntax::{
    error::SyntaxError,
    keywords::{
        KW_LET, KW_PROTECTED, OP_ASSIGN, PUNC_COLON, PUNC_DOLLAR, PUNC_DOT, PUNC_LBRACE,
        PUNC_LBRACKET, PUNC_RBRACE, PUNC_RBRACKET, PUNC_SEMI,
    },
    parse_result::{ParseResult, ProtectedVariable, VariableDeclaration},
    reader::{expect, TokenReader},
    token::TokenType,
    variable_context::{Variable, VariableValue},
};

pub struct VariableParser;
impl Parse for VariableParser {
    fn can_parse(&self, r: &TokenReader) -> bool {
        r.is_keyword(KW_LET) || r.is_keyword(KW_PROTECTED)
    }
    fn parse(
        &self,
        r: &mut TokenReader,
        result: &mut ParseResult,
        _fs: &dyn Fs,
    ) -> Result<(), SyntaxError> {
        let protected = r.is_keyword(KW_PROTECTED);
        let (name, value, declaration) = if protected {
            parse_protected_declaration(r)?
        } else {
            let (var, declaration) = parse_located_declaration(r)?;
            (var.name, Some(var.value), declaration)
        };
        result.let_variable_locations.insert(
            name.clone(),
            (
                declaration.file.clone(),
                declaration.line,
                declaration.character,
            ),
        );
        result.variable_declarations.push(declaration.clone());
        if protected {
            result.protected_variables.push(ProtectedVariable {
                declaration,
                has_value: value.is_some(),
            });
        }
        if let Some(value) = value {
            result.file_variables.push(Variable { name, value });
        }
        Ok(())
    }
}

pub fn parse_located_declaration(
    r: &mut TokenReader,
) -> Result<(Variable, VariableDeclaration), SyntaxError> {
    let declaration = parse_declaration_name(r)?;
    expect_assignment(r, format!("Expected '{OP_ASSIGN}'"))?;
    let value = parse_variable_value(r)?;
    expect_semicolon(r)?;
    let name = declaration.name.clone();
    Ok((Variable { name, value }, declaration))
}

fn parse_protected_declaration(
    r: &mut TokenReader,
) -> Result<(String, Option<VariableValue>, VariableDeclaration), SyntaxError> {
    r.advance();
    r.skip_ignorable();
    let declaration = parse_declaration_name(r)?;
    let value = if r.cur().is_some_and(is_semicolon) {
        None
    } else {
        expect_assignment(r, format!("Expected '{OP_ASSIGN}' or '{PUNC_SEMI}'"))?;
        Some(parse_variable_value(r)?)
    };
    expect_semicolon(r)?;
    Ok((declaration.name.clone(), value, declaration))
}

fn parse_declaration_name(r: &mut TokenReader) -> Result<VariableDeclaration, SyntaxError> {
    expect(
        r,
        |t| t.token_type == TokenType::Keyword && t.value == KW_LET,
        format!("Expected '{KW_LET}'"),
    )?;
    r.advance();
    r.skip_ignorable();
    let name_tok = expect(
        r,
        |t| matches!(t.token_type, TokenType::Identifier),
        "Expected identifier",
    )?;
    let (line_1, col_1) = r.get_line_col(name_tok.span.start);
    r.advance();
    r.skip_ignorable();
    Ok(VariableDeclaration {
        name: name_tok.value,
        file: r.file_path.to_string_lossy().to_string(),
        line: line_1.saturating_sub(1),
        character: col_1.saturating_sub(1),
    })
}

fn expect_assignment(r: &mut TokenReader, message: String) -> Result<(), SyntaxError> {
    expect(
        r,
        |t| t.token_type == TokenType::Operator && t.value == OP_ASSIGN,
        message,
    )?;
    r.advance();
    r.skip_ignorable();
    Ok(())
}

fn expect_semicolon(r: &mut TokenReader) -> Result<(), SyntaxError> {
    r.skip_ignorable();
    expect(r, is_semicolon, format!("Expected '{PUNC_SEMI}'"))?;
    r.advance();
    Ok(())
}

fn is_semicolon(t: &crate::syntax::token::Token) -> bool {
    t.token_type == TokenType::Punctuation && t.value == PUNC_SEMI
}

fn parse_variable_value(r: &mut TokenReader) -> Result<VariableValue, SyntaxError> {
    let token = if let Some(t) = r.cur() {
        t.clone()
    } else {
        return Err(r.create_error(
            "Expected variable value".into(),
            r.source.len()..r.source.len(),
        ));
    };

    match token.token_type {
        TokenType::Identifier => parse_identifier_value(r, &token),
        TokenType::String => {
            let raw = &token.value[1..token.value.len() - 1];
            let s = unescape_string(&normalize_multiline_string(raw, " "));
            r.advance();
            Ok(VariableValue::String(s))
        }
        TokenType::Punctuation if token.value == PUNC_LBRACKET => Err(r.create_error_with_file(
            "Array values are not supported. Use '$[\"key\": \"value\"]' for a headers map.".into(),
            token.span.clone(),
        )),
        TokenType::Punctuation if token.value == PUNC_DOLLAR => {
            let mut lookahead = 1;
            while let Some(next) = r.peek(lookahead) {
                if matches!(
                    next.token_type,
                    TokenType::Whitespace | TokenType::Newline | TokenType::Comment
                ) {
                    lookahead += 1;
                    continue;
                }
                if next.token_type == TokenType::Punctuation && next.value == PUNC_LBRACKET {
                    return parse_headers_variable(r);
                }
                break;
            }
            parse_json_value(r)
        }
        TokenType::Punctuation if token.value == PUNC_LBRACE => Err(r.create_error_with_file(
            "Bare '{' syntax is not supported. Use '${' prefix.".into(),
            token.span.clone(),
        )),
        _ => Err(r.create_error(
            "Expected identifier, string, JSON object, or headers map for variable value".into(),
            token.span.clone(),
        )),
    }
}

fn parse_identifier_value(
    r: &mut TokenReader,
    t: &crate::syntax::token::Token,
) -> Result<VariableValue, SyntaxError> {
    let ref_name = t.value.clone();
    if crate::syntax::functions::is_known_namespace(&ref_name) {
        r.advance();
        r.skip_ignorable();
        if let Some(dot) = r.cur() {
            if dot.token_type == TokenType::Punctuation && dot.value == PUNC_DOT {
                r.advance();
                r.skip_ignorable();
                parse_system_function(r, &ref_name)
            } else {
                Ok(VariableValue::Reference(ref_name))
            }
        } else {
            Ok(VariableValue::Reference(ref_name))
        }
    } else {
        r.advance();
        Ok(VariableValue::Reference(ref_name))
    }
}

fn parse_headers_variable(r: &mut TokenReader) -> Result<VariableValue, SyntaxError> {
    r.advance(); // consume $
    r.skip_ignorable();
    expect(
        r,
        |t| t.token_type == TokenType::Punctuation && t.value == PUNC_LBRACKET,
        format!("Expected '{PUNC_LBRACKET}'"),
    )?;
    r.advance(); // consume [
    let mut headers = Vec::new();
    loop {
        r.skip_ignorable();
        if let Some(ct) = r.cur() {
            if ct.token_type == TokenType::Punctuation && ct.value == PUNC_RBRACKET {
                r.advance();
                break;
            }
            if ct.token_type == TokenType::String {
                let key = unescape_string(&ct.value[1..ct.value.len() - 1]);
                r.advance();
                r.skip_ignorable();
                expect(
                    r,
                    |t| t.token_type == TokenType::Punctuation && t.value == PUNC_COLON,
                    format!("Expected '{PUNC_COLON}'"),
                )?;
                r.advance();
                r.skip_ignorable();
                let val_tok = expect(
                    r,
                    |t| matches!(t.token_type, TokenType::String | TokenType::Identifier),
                    "Expected string literal or identifier",
                )?;
                let val = if val_tok.token_type == TokenType::String {
                    unescape_string(&val_tok.value[1..val_tok.value.len() - 1])
                } else {
                    val_tok.value.clone()
                };
                r.advance();
                headers.push((key, val));
                consume_headers_entry_separator(r)?;
                continue;
            }
        }
        return Err(headers_map_entry_error(r));
    }
    Ok(VariableValue::Headers(headers))
}

fn parse_json_value(r: &mut TokenReader) -> Result<VariableValue, SyntaxError> {
    r.advance();
    r.skip_ignorable();
    let _ = expect(
        r,
        |tk| tk.token_type == TokenType::Punctuation && tk.value == PUNC_LBRACE,
        format!("Expected '{PUNC_LBRACE}'"),
    )?;
    let mut depth = 0;
    let mut collected = String::new();
    while let Some(tok) = r.cur() {
        if tok.token_type == TokenType::Punctuation {
            if tok.value == PUNC_LBRACE {
                depth += 1;
            }
            if tok.value == PUNC_RBRACE {
                depth -= 1;
            }
            collected.push_str(&tok.value);
            r.advance();
            if depth == 0 {
                break;
            }
        } else {
            collected.push_str(&tok.value);
            r.advance();
        }
    }
    Ok(VariableValue::Json(collected))
}
