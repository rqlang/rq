use super::{
    analysis::{analyze, protection_errors},
    error::SyntaxError,
    fs::Fs,
    parse_result::{
        is_protected, EndpointDefinition, ParseResult, ProtectedVariable, RequestScope,
        RequestWithVariables, VariableDeclaration,
    },
    token::Token,
    ui_color::UiColor,
    variable_context::Variable,
};
use crate::syntax::auth::Config as AuthConfig;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub struct RqFile {
    pub path: PathBuf,
    pub requests: Vec<RequestWithVariables>,
    pub request_scopes: Vec<RequestScope>,
    pub environments: HashMap<String, Vec<Variable>>,
    pub environment_locations: HashMap<String, (String, usize, usize)>,
    pub environment_colors: HashMap<String, UiColor>,
    pub confirm_environments: HashSet<String>,
    pub auth_providers: HashMap<String, AuthConfig>,
    pub endpoints: HashMap<String, EndpointDefinition>,
    pub file_variables: Vec<Variable>,
    pub imported_files: Vec<PathBuf>,
    pub let_variable_locations: HashMap<String, (String, usize, usize)>,
    pub env_variable_locations: HashMap<String, HashMap<String, (String, usize, usize)>>,
    pub variable_declarations: Vec<VariableDeclaration>,
    pub protected_variables: Vec<ProtectedVariable>,
}

impl RqFile {
    pub fn from_content(
        path: PathBuf,
        content: &str,
        fs: &dyn Fs,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (rq_file, errors) = Self::from_content_with_protection_errors(path, content, fs)?;
        match errors.into_iter().next() {
            Some(error) => Err(Box::new(error)),
            None => Ok(rq_file),
        }
    }

    pub fn from_content_with_protection_errors(
        path: PathBuf,
        content: &str,
        fs: &dyn Fs,
    ) -> Result<(Self, Vec<SyntaxError>), Box<dyn std::error::Error>> {
        let tokens = crate::syntax::tokenize(content).map_err(|mut e| {
            e.file_path = Some(path.to_string_lossy().to_string());
            e
        })?;
        let parse_result = analyze(&tokens, path.clone(), content, fs)?;
        let rq_file = Self::from_parse_result(path, parse_result);
        let errors = protection_errors(&rq_file);
        Ok((rq_file, errors))
    }

    pub fn is_protected(&self, name: &str) -> bool {
        is_protected(&self.protected_variables, name)
    }

    pub fn from_content_lenient(path: PathBuf, content: &str, fs: &dyn Fs) -> Self {
        let tokens = match crate::syntax::tokenize(content) {
            Ok(tokens) => tokens,
            Err(error) => match Self::tokenize_before_error(content, &error) {
                Some(tokens) => tokens,
                None => return Self::empty(path),
            },
        };
        let parse_result =
            crate::syntax::analysis::analyze_lenient(&tokens, path.clone(), content, fs);
        Self::from_parse_result(path, parse_result)
    }

    fn tokenize_before_error(content: &str, error: &SyntaxError) -> Option<Vec<Token>> {
        let line_start = content.get(..error.span.start)?.rfind('\n')?;
        crate::syntax::tokenize(&content[..line_start]).ok()
    }

    fn empty(path: PathBuf) -> Self {
        Self::from_parse_result(path, ParseResult::default())
    }

    fn from_parse_result(path: PathBuf, parse_result: ParseResult) -> Self {
        Self {
            path,
            requests: parse_result.requests,
            request_scopes: parse_result.request_scopes,
            environments: parse_result.environments,
            environment_locations: parse_result.environment_locations,
            environment_colors: parse_result.environment_colors,
            confirm_environments: parse_result.confirm_environments,
            auth_providers: parse_result.auth_providers,
            endpoints: parse_result.endpoints,
            file_variables: parse_result.file_variables,
            imported_files: parse_result.imported_files,
            let_variable_locations: parse_result.let_variable_locations,
            env_variable_locations: parse_result.env_variable_locations,
            variable_declarations: parse_result.variable_declarations,
            protected_variables: parse_result.protected_variables,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RqFile;
    use crate::native::NativeFs;
    use crate::syntax::parse_result::{
        OutputPath, Request, RequestScope, RequiredVariable, VariableDeclaration,
    };
    use std::path::PathBuf;

    fn parse(source: &str) -> RqFile {
        RqFile::from_content_lenient(PathBuf::from("test.rq"), source, &NativeFs)
    }

    fn requests_of(source: &str) -> Vec<Request> {
        parse(source)
            .requests
            .into_iter()
            .map(|req_with_vars| req_with_vars.request)
            .collect()
    }

    fn scopes_of(source: &str) -> Vec<RequestScope> {
        parse(source).request_scopes
    }

    fn required_names(scope: &RequestScope) -> Vec<&str> {
        scope
            .required_variables
            .iter()
            .map(|required| required.name.as_str())
            .collect()
    }

    #[test]
    fn request_scope_covers_its_attributes_and_semicolon() {
        let source = "let a = \"1\";\n[required(id)]\nrq get(id);\nlet b = \"2\";\n";
        let target = &scopes_of(source)[0];
        assert_eq!(&source[target.span.clone()], "[required(id)]\nrq get(id);");
    }

    #[test]
    fn endpoint_request_scope_records_the_endpoint_header() {
        let source = "[timeout(5)]\nep items(\"http://x\") {\n    rq get(\"/\");\n}\n";
        let target = scopes_of(source)[0].endpoint_header.clone();
        assert_eq!(
            target.map(|header| &source[header]),
            Some("[timeout(5)]\nep items(\"http://x\") {")
        );
    }

    #[test]
    fn top_level_request_scope_has_no_endpoint_header() {
        let target = scopes_of("rq get(\"http://x\");\n");
        assert_eq!(target[0].endpoint_header, None);
    }

    #[test]
    fn each_request_keeps_its_own_required_variable_location() {
        let source = "[required(id)]\nrq a(id);\n\n[required(id)]\nrq b(id);\n";
        let target: Vec<Vec<RequiredVariable>> = requests_of(source)
            .into_iter()
            .map(|request| request.required_variables)
            .collect();
        assert_eq!(
            target,
            vec![
                vec![RequiredVariable {
                    name: "id".to_string(),
                    line: 0,
                    character: 10,
                }],
                vec![RequiredVariable {
                    name: "id".to_string(),
                    line: 3,
                    character: 10,
                }],
            ]
        );
    }

    #[test]
    fn lenient_parse_resumes_at_the_request_after_an_unclosed_one() {
        let source = "rq get(\"http://x\"\n\n[required(id)]\nrq other(\"{{id}}\");\n";
        let target: Vec<(String, Vec<String>)> = requests_of(source)
            .into_iter()
            .map(|request| {
                (
                    request.name.clone(),
                    request.required_names().cloned().collect(),
                )
            })
            .collect();
        assert_eq!(target, vec![("other".to_string(), vec!["id".to_string()])]);
    }

    #[test]
    fn unparsed_request_keeps_its_scope() {
        let source = "[required(id)]\nrq get(id\n\nrq other(\"http://x\");\n";
        let target = &scopes_of(source)[0];
        assert_eq!(
            (&source[target.span.clone()], required_names(target)),
            ("[required(id)]\nrq get(id", vec!["id"])
        );
    }

    #[test]
    fn broken_request_does_not_drop_its_endpoint_siblings() {
        let source = "ep items(\"http://x\") {\n    [required(id)]\n    rq get(id);\n    rq get(\"/\");\n}\n";
        let target: Vec<String> = requests_of(source)
            .into_iter()
            .map(|request| request.name)
            .collect();
        assert_eq!(target, vec!["items/get".to_string()]);
    }

    #[test]
    fn broken_endpoint_request_keeps_its_scope_and_header() {
        let source = "ep items(\"http://x/{{id}}\") {\n    [required(id)]\n    rq get(id\n    rq list();\n}\n";
        let scopes = scopes_of(source);
        let target: Vec<(&str, Option<&str>, Vec<&str>)> = scopes
            .iter()
            .map(|scope| {
                (
                    &source[scope.span.clone()],
                    scope.endpoint_header.clone().map(|header| &source[header]),
                    required_names(scope),
                )
            })
            .collect();
        assert_eq!(
            target,
            vec![
                (
                    "[required(id)]\n    rq get(id",
                    Some("ep items(\"http://x/{{id}}\") {"),
                    vec!["id"]
                ),
                (
                    "rq list();",
                    Some("ep items(\"http://x/{{id}}\") {"),
                    vec![]
                ),
            ]
        );
    }

    #[test]
    fn imported_request_scope_is_part_of_the_importing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("child.rq"),
            "[required(id)]\nrq get(\"http://x/{{id}}\");\n",
        )
        .expect("child.rq");
        let main = dir.path().join("main.rq");
        let source = "import \"child\";\n";
        std::fs::write(&main, source).expect("main.rq");
        let target = RqFile::from_content_lenient(main, source, &NativeFs);
        assert_eq!(
            target
                .request_scopes
                .iter()
                .map(required_names)
                .collect::<Vec<_>>(),
            vec![vec!["id"]]
        );
    }

    fn output_of(request: &Request) -> Vec<(&str, bool, bool)> {
        request
            .output
            .iter()
            .map(|output| {
                (
                    output.path.as_str(),
                    output.is_folder,
                    output.applies_to_every_body,
                )
            })
            .collect()
    }

    #[test]
    fn request_output_applies_to_every_body_from_the_folder_of_its_file() {
        let target = RqFile::from_content_lenient(
            PathBuf::from("api/test.rq"),
            "[output(\"logo.png\")]\nrq logo(\"http://x/logo\");\n",
            &NativeFs,
        );
        assert_eq!(
            target.requests[0].request.output,
            vec![OutputPath {
                path: "logo.png".to_string(),
                base_dir: "api".to_string(),
                is_folder: false,
                applies_to_every_body: true,
            }]
        );
    }

    #[test]
    fn an_endpoint_output_ending_with_a_dot_segment_is_a_folder() {
        let target = RqFile::from_content_lenient(
            PathBuf::from("api/test.rq"),
            "[output(\"downloads/.\")]\nep api(\"http://x\") {\n  rq get();\n}\n",
            &NativeFs,
        );
        assert_eq!(
            output_of(&target.requests[0].request),
            vec![("downloads/.", true, false)]
        );
    }

    #[test]
    fn output_chains_template_endpoint_and_request_outermost_first() {
        let source = "[output(\"downloads/\")]\nep base(\"http://x\");\n\n[output(\"reports/\")]\nep reports<base>(\"/reports\") {\n  [output(\"report.pdf\")]\n  rq get();\n}\n";
        let target = &requests_of(source)[0];
        assert_eq!(
            output_of(target),
            vec![
                ("downloads/", true, false),
                ("reports/", true, false),
                ("report.pdf", false, true),
            ]
        );
    }

    #[test]
    fn endpoint_request_without_output_inherits_only_the_folders() {
        let source = "[output(\"downloads/\")]\nep reports(\"http://x\") {\n  rq list();\n}\n";
        let target = &requests_of(source)[0];
        assert_eq!(output_of(target), vec![("downloads/", true, false)]);
    }

    #[test]
    fn output_ending_with_a_backslash_is_a_folder() {
        let target = &requests_of("[output('downloads\\\\')]\nrq get(\"http://x\");\n")[0];
        assert_eq!(output_of(target), vec![("downloads\\", true, true)]);
    }

    #[test]
    fn output_folder_is_decided_on_the_written_text() {
        let source = "let dir = \"downloads/\";\n[output(\"{{dir}}\")]\nrq get(\"http://x\");\n";
        let target = &requests_of(source)[0];
        assert_eq!(output_of(target), vec![("{{dir}}", false, true)]);
    }

    #[test]
    fn request_declaration_starts_at_its_first_attribute() {
        let target =
            &requests_of("let a = \"1\";\n\n[timeout(5)]\n[auth(\"x\")]\nrq get(\"http://x\");\n")
                [0];
        assert_eq!((target.declaration_line, target.line), (2, 4));
    }

    fn strict(source: &str) -> RqFile {
        RqFile::from_content(PathBuf::from("test.rq"), source, &NativeFs).expect("parse")
    }

    #[test]
    fn protected_variable_with_value_is_a_file_variable() {
        let target = strict("protected let host = \"http://x\";\n");
        assert_eq!(
            (
                target.file_variables.len(),
                target.protected_variables[0].has_value
            ),
            (1, true)
        );
    }

    #[test]
    fn protected_variable_without_value_is_not_a_file_variable() {
        let target = strict("protected let host;\n");
        assert_eq!(
            (
                target.file_variables.len(),
                target.protected_variables[0].has_value
            ),
            (0, false)
        );
    }

    #[test]
    fn protected_variable_points_at_its_name() {
        let target = strict("\nprotected  let  host;\n");
        assert_eq!(
            target.protected_variables[0].declaration,
            VariableDeclaration {
                name: "host".to_string(),
                file: "test.rq".to_string(),
                line: 1,
                character: 16,
            }
        );
    }

    #[test]
    fn endpoint_variables_are_recorded_as_declarations() {
        let target =
            strict("let a = \"1\";\nep e(\"http://x\") {\n  let a = \"2\";\n  rq get();\n}\n");
        let lines: Vec<usize> = target
            .variable_declarations
            .iter()
            .map(|declaration| declaration.line)
            .collect();
        assert_eq!(lines, vec![0, 2]);
    }

    #[test]
    fn protected_variable_is_rejected_inside_an_endpoint() {
        let target = RqFile::from_content(
            PathBuf::from("test.rq"),
            "ep e(\"http://x\") {\n  protected let a = \"1\";\n}\n",
            &NativeFs,
        );
        assert!(target.is_err_and(|e| e
            .to_string()
            .contains("'protected' is only allowed on top-level variables")));
    }
}
