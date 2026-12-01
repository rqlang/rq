use super::{
    error::SyntaxError,
    fs::Fs,
    parse_result::ParseResult,
    parse_result::{ProtectedVariable, VariableDeclaration},
    parsers::utils::starts_top_level_statement,
    parsers::{
        AuthParser, EndpointParser, EnvironmentParser, ImportParser, Parse, RequestParser,
        VariableParser,
    },
    reader::TokenReader,
    rq_file::RqFile,
    variable_context::Variable,
};
use std::path::PathBuf;

pub fn analyze(
    tokens: &[super::token::Token],
    file_path: PathBuf,
    source: &str,
    fs: &dyn Fs,
) -> Result<ParseResult, SyntaxError> {
    analyze_impl(tokens, file_path, source, fs, false)
}

pub fn analyze_lenient(
    tokens: &[super::token::Token],
    file_path: PathBuf,
    source: &str,
    fs: &dyn Fs,
) -> ParseResult {
    analyze_impl(tokens, file_path, source, fs, true).unwrap_or_default()
}

pub fn protection_errors(rq_file: &RqFile) -> Vec<SyntaxError> {
    let owners = protection_owners(&rq_file.protected_variables);
    let mut errors = redefinition_errors(rq_file, &owners);
    errors.extend(required_protected_errors(rq_file, &owners));
    errors.extend(missing_environment_value_errors(rq_file, &owners));
    errors
}

fn protection_owners(protected: &[ProtectedVariable]) -> Vec<&ProtectedVariable> {
    let mut owners: Vec<&ProtectedVariable> = Vec::new();
    for candidate in protected {
        if !owners
            .iter()
            .any(|owner| owner.declaration.name == candidate.declaration.name)
        {
            owners.push(candidate);
        }
    }
    owners
}

fn redefinition_errors(rq_file: &RqFile, owners: &[&ProtectedVariable]) -> Vec<SyntaxError> {
    rq_file
        .variable_declarations
        .iter()
        .filter(|declaration| {
            owners.iter().any(|owner| {
                owner.declaration.name == declaration.name && owner.declaration != **declaration
            })
        })
        .map(|declaration| {
            error_at(
                declaration,
                format!(
                    "Variable '{}' is protected and cannot be redefined",
                    declaration.name
                ),
            )
        })
        .collect()
}

fn required_protected_errors(rq_file: &RqFile, owners: &[&ProtectedVariable]) -> Vec<SyntaxError> {
    rq_file
        .request_scopes
        .iter()
        .flat_map(|scope| {
            scope
                .required_variables
                .iter()
                .map(|required| VariableDeclaration {
                    name: required.name.clone(),
                    file: scope.source_path.clone(),
                    line: required.line,
                    character: required.character,
                })
        })
        .filter(|required| {
            owners
                .iter()
                .any(|owner| owner.declaration.name == required.name)
        })
        .map(|required| {
            error_at(
                &required,
                format!(
                    "Variable '{}' is protected and cannot be declared with 'required'",
                    required.name
                ),
            )
        })
        .collect()
}

fn missing_environment_value_errors(
    rq_file: &RqFile,
    owners: &[&ProtectedVariable],
) -> Vec<SyntaxError> {
    let mut environments: Vec<(&String, &Vec<Variable>)> = rq_file.environments.iter().collect();
    environments.sort_by(|a, b| a.0.cmp(b.0));
    let mut errors = Vec::new();
    for owner in owners.iter().filter(|owner| !owner.has_value) {
        let name = &owner.declaration.name;
        for (env_name, variables) in &environments {
            if variables.iter().any(|variable| &variable.name == name) {
                continue;
            }
            let Some((file, line, character)) = rq_file.environment_locations.get(*env_name) else {
                continue;
            };
            let location = VariableDeclaration {
                name: (*env_name).clone(),
                file: file.clone(),
                line: *line,
                character: *character,
            };
            errors.push(error_at(
                &location,
                format!("Environment '{env_name}' must set '{name}', declared as 'protected let {name};'"),
            ));
        }
    }
    errors
}

fn error_at(declaration: &VariableDeclaration, message: String) -> SyntaxError {
    SyntaxError::with_file(
        message,
        declaration.line + 1,
        declaration.character + 1,
        0..0,
        declaration.file.clone(),
    )
}

fn analyze_impl(
    tokens: &[super::token::Token],
    file_path: PathBuf,
    source: &str,
    fs: &dyn Fs,
    lenient: bool,
) -> Result<ParseResult, SyntaxError> {
    let mut r = TokenReader::new(tokens.to_vec(), file_path, source.to_string());
    r.lenient = lenient;
    let mut result = ParseResult::default();

    let parsers: Vec<Box<dyn Parse>> = vec![
        Box::new(ImportParser),
        Box::new(VariableParser),
        Box::new(EnvironmentParser),
        Box::new(AuthParser),
        Box::new(EndpointParser),
        Box::new(RequestParser),
    ];

    while !r.is_end() {
        r.skip_ignorable();
        if r.is_end() {
            break;
        }

        let mut parsed = false;
        for parser in &parsers {
            if parser.can_parse(&r) {
                let saved_idx = r.idx;
                match parser.parse(&mut r, &mut result, fs) {
                    Ok(()) => {}
                    Err(_) if lenient => {
                        r.idx = saved_idx;
                        r.skip_statement(&starts_top_level_statement);
                    }
                    Err(e) => return Err(e),
                }
                parsed = true;
                break;
            }
        }

        if !parsed {
            if lenient {
                r.advance();
            } else if let Some(tok) = r.cur() {
                return Err(r.create_error_with_file(
                    format!("Unexpected token '{}' at top level", tok.value),
                    tok.span.clone(),
                ));
            } else {
                return Err(r.create_error_with_file(
                    "Unexpected end of tokens".into(),
                    r.source.len()..r.source.len(),
                ));
            }
        }
    }
    Ok(result)
}
