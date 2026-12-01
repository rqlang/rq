use crate::syntax::parse_result::{is_protected, ProtectedVariable};
use crate::syntax::RqFile;

const SECRET_VIOLATION: &str = "set by a secret (.env file or RQ__ environment variable)";
const RUNTIME_VIOLATION: &str = "overridden at run time";

fn protection_message(name: &str, violation: &str) -> String {
    format!("Variable '{name}' is protected and cannot be {violation}")
}

#[derive(Debug, Clone, PartialEq)]
pub enum VariableValue {
    String(String),
    Json(String),
    Reference(String),
    Headers(Vec<(String, String)>),
    SystemFunction { name: String, args: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    pub name: String,
    pub value: VariableValue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariableContext {
    pub file_variables: Vec<Variable>,
    pub environment_variables: Vec<Variable>,
    pub secret_variables: Vec<Variable>,
    pub endpoint_variables: Vec<Variable>,
    pub request_variables: Vec<Variable>,
    pub cli_variables: Vec<Variable>,
    pub protected_variables: Vec<ProtectedVariable>,
}

#[derive(Default, Clone)]
pub struct VariableContextBuilder {
    file_variables: Vec<Variable>,
    environment_variables: Vec<Variable>,
    secret_variables: Vec<Variable>,
    endpoint_variables: Vec<Variable>,
    request_variables: Vec<Variable>,
    cli_variables: Vec<Variable>,
    protected_variables: Vec<ProtectedVariable>,
}

impl VariableContextBuilder {
    pub fn file_variables(mut self, v: Vec<Variable>) -> Self {
        self.file_variables = v;
        self
    }

    pub fn environment_variables(mut self, v: Vec<Variable>) -> Self {
        self.environment_variables = v;
        self
    }

    pub fn secret_variables(mut self, v: Vec<Variable>) -> Self {
        self.secret_variables = v;
        self
    }

    pub fn endpoint_variables(mut self, v: Vec<Variable>) -> Self {
        self.endpoint_variables = v;
        self
    }

    pub fn request_variables(mut self, v: Vec<Variable>) -> Self {
        self.request_variables = v;
        self
    }

    pub fn cli_variables(mut self, v: Vec<Variable>) -> Self {
        self.cli_variables = v;
        self
    }

    pub fn protected_variables(mut self, v: Vec<ProtectedVariable>) -> Self {
        self.protected_variables = v;
        self
    }

    pub fn build(self) -> VariableContext {
        VariableContext {
            file_variables: self.file_variables,
            environment_variables: self.environment_variables,
            secret_variables: self.secret_variables,
            endpoint_variables: self.endpoint_variables,
            request_variables: self.request_variables,
            cli_variables: self.cli_variables,
            protected_variables: self.protected_variables,
        }
    }
}

impl VariableValue {
    pub fn display(&self) -> String {
        match self {
            VariableValue::String(s) => format!("\"{s}\""),
            VariableValue::Reference(s) => s.clone(),
            VariableValue::Json(s) => format!("${{{s}}}"),
            VariableValue::Headers(pairs) => {
                let inner = pairs
                    .iter()
                    .map(|(k, v)| format!("\"{k}\": \"{v}\""))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("$[{inner}]")
            }
            VariableValue::SystemFunction { name, args } => {
                if args.is_empty() {
                    format!("{name}()")
                } else {
                    let inner = args
                        .iter()
                        .map(|a| format!("\"{a}\""))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{name}({inner})")
                }
            }
        }
    }
}

impl VariableContext {
    pub fn builder() -> VariableContextBuilder {
        VariableContextBuilder::default()
    }

    pub fn for_file(
        rq_file: &RqFile,
        environment: Option<&str>,
        secrets: Vec<Variable>,
    ) -> VariableContextBuilder {
        let environment_variables = environment
            .and_then(|name| rq_file.environments.get(name))
            .cloned()
            .unwrap_or_default();
        Self::builder()
            .file_variables(rq_file.file_variables.clone())
            .environment_variables(environment_variables)
            .secret_variables(secrets)
            .protected_variables(rq_file.protected_variables.clone())
    }

    pub fn as_map(&self) -> std::collections::HashMap<&str, &VariableValue> {
        let mut map = std::collections::HashMap::new();
        for var in &self.file_variables {
            map.insert(var.name.as_str(), &var.value);
        }
        for var in &self.environment_variables {
            map.insert(var.name.as_str(), &var.value);
        }
        for var in &self.secret_variables {
            map.insert(var.name.as_str(), &var.value);
        }
        for var in &self.endpoint_variables {
            map.insert(var.name.as_str(), &var.value);
        }
        for var in &self.request_variables {
            map.insert(var.name.as_str(), &var.value);
        }
        for var in &self.cli_variables {
            map.insert(var.name.as_str(), &var.value);
        }
        map
    }

    pub fn source_of(&self, name: &str) -> Option<&'static str> {
        let levels: [(&'static str, &Vec<Variable>); 6] = [
            ("cli", &self.cli_variables),
            ("request", &self.request_variables),
            ("endpoint", &self.endpoint_variables),
            ("secret", &self.secret_variables),
            ("env", &self.environment_variables),
            ("let", &self.file_variables),
        ];
        levels
            .into_iter()
            .find(|(_, variables)| variables.iter().any(|v| v.name == name))
            .map(|(level, _)| level)
    }

    pub fn declared_value(&self, name: &str) -> Option<&VariableValue> {
        self.environment_variables
            .iter()
            .rev()
            .chain(self.file_variables.iter().rev())
            .find(|v| v.name == name)
            .map(|v| &v.value)
    }

    pub fn must_be_set_by_environment(&self, name: &str) -> bool {
        self.protected_variables
            .iter()
            .any(|protected| protected.declaration.name == name && !protected.has_value)
    }

    pub fn protection_error(&self) -> Option<String> {
        let layers: [(&str, &Vec<Variable>); 2] = [
            (SECRET_VIOLATION, &self.secret_variables),
            (RUNTIME_VIOLATION, &self.cli_variables),
        ];
        layers.into_iter().find_map(|(violation, variables)| {
            variables
                .iter()
                .find(|variable| is_protected(&self.protected_variables, &variable.name))
                .map(|variable| protection_message(&variable.name, violation))
        })
    }

    pub fn protected_secrets(&self) -> Vec<(&ProtectedVariable, String)> {
        let mut reported: Vec<&str> = Vec::new();
        self.secret_variables
            .iter()
            .filter_map(|secret| {
                self.protected_variables
                    .iter()
                    .find(|protected| protected.declaration.name == secret.name)
            })
            .filter(|protected| {
                let name = protected.declaration.name.as_str();
                let first = !reported.contains(&name);
                reported.push(name);
                first
            })
            .map(|protected| {
                (
                    protected,
                    protection_message(&protected.declaration.name, SECRET_VIOLATION),
                )
            })
            .collect()
    }

    pub fn all_variables(&self) -> Vec<Variable> {
        let mut all = Vec::new();
        all.extend(self.file_variables.clone());
        all.extend(self.environment_variables.clone());
        all.extend(self.secret_variables.clone());
        all.extend(self.endpoint_variables.clone());
        all.extend(self.request_variables.clone());
        all.extend(self.cli_variables.clone());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::{Variable, VariableContext, VariableContextBuilder, VariableValue};
    use crate::syntax::parse_result::{ProtectedVariable, VariableDeclaration};

    fn host(level: &str) -> Vec<Variable> {
        vec![Variable {
            name: "host".to_string(),
            value: VariableValue::String(level.to_string()),
        }]
    }

    fn context_from(lowest_level: usize) -> VariableContext {
        let defined = |level: usize, label: &str| {
            if level >= lowest_level {
                host(label)
            } else {
                Vec::new()
            }
        };
        VariableContext::builder()
            .file_variables(defined(5, "let"))
            .environment_variables(defined(4, "env"))
            .secret_variables(defined(3, "secret"))
            .endpoint_variables(defined(2, "endpoint"))
            .request_variables(defined(1, "request"))
            .cli_variables(defined(0, "cli"))
            .build()
    }

    #[test]
    fn source_of_names_the_level_whose_value_wins() {
        for (lowest_level, label) in ["cli", "request", "endpoint", "secret", "env", "let"]
            .into_iter()
            .enumerate()
        {
            let target = context_from(lowest_level);
            let winning = target.as_map().get("host").map(|value| (*value).clone());
            assert_eq!(target.source_of("host"), Some(label));
            assert_eq!(winning, Some(VariableValue::String(label.to_string())));
        }
    }

    #[test]
    fn declared_value_prefers_the_environment_over_let() {
        let target = VariableContext::builder()
            .file_variables(host("let"))
            .environment_variables(host("env"))
            .build();
        assert_eq!(
            target.declared_value("host"),
            Some(&VariableValue::String("env".to_string()))
        );
    }

    #[test]
    fn declared_value_takes_the_last_let_definition() {
        let target = VariableContext::builder()
            .file_variables([host("imported"), host("local")].concat())
            .build();
        assert_eq!(
            target.declared_value("host"),
            Some(&VariableValue::String("local".to_string()))
        );
    }

    #[test]
    fn declared_value_ignores_secrets() {
        let target = VariableContext::builder()
            .file_variables(host("let"))
            .secret_variables(host("secret"))
            .build();
        assert_eq!(
            target.declared_value("host"),
            Some(&VariableValue::String("let".to_string()))
        );
    }

    #[test]
    fn source_of_an_undefined_variable_is_none() {
        let target = VariableContext::builder().build();
        assert_eq!(target.source_of("host"), None);
    }

    fn protected_host() -> Vec<ProtectedVariable> {
        vec![ProtectedVariable {
            declaration: VariableDeclaration {
                name: "host".to_string(),
                file: "main.rq".to_string(),
                line: 0,
                character: 14,
            },
            has_value: true,
        }]
    }

    fn protection_error_with(builder: VariableContextBuilder) -> Option<String> {
        builder
            .protected_variables(protected_host())
            .build()
            .protection_error()
    }

    #[test]
    fn an_environment_may_set_a_protected_variable() {
        let target = protection_error_with(
            VariableContext::builder()
                .file_variables(host("let"))
                .environment_variables(host("env")),
        );
        assert_eq!(target, None);
    }

    #[test]
    fn a_secret_cannot_set_a_protected_variable() {
        let target =
            protection_error_with(VariableContext::builder().secret_variables(host("secret")));
        assert_eq!(
            target.as_deref(),
            Some("Variable 'host' is protected and cannot be set by a secret (.env file or RQ__ environment variable)")
        );
    }

    #[test]
    fn a_runtime_value_cannot_override_a_protected_variable() {
        let target = protection_error_with(VariableContext::builder().cli_variables(host("cli")));
        assert_eq!(
            target.as_deref(),
            Some("Variable 'host' is protected and cannot be overridden at run time")
        );
    }

    fn protected(name: &str, line: usize) -> ProtectedVariable {
        ProtectedVariable {
            declaration: VariableDeclaration {
                name: name.to_string(),
                file: "main.rq".to_string(),
                line,
                character: 14,
            },
            has_value: true,
        }
    }

    fn secret(name: &str) -> Variable {
        Variable {
            name: name.to_string(),
            value: VariableValue::String("secret".to_string()),
        }
    }

    #[test]
    fn each_protected_secret_is_reported_at_its_own_declaration() {
        let context = VariableContext::builder()
            .protected_variables(vec![protected("base_url", 0), protected("tenant", 1)])
            .secret_variables(vec![secret("tenant"), secret("base_url"), secret("tenant")])
            .build();
        let target: Vec<(usize, String)> = context
            .protected_secrets()
            .into_iter()
            .map(|(protected, message)| (protected.declaration.line, message))
            .collect();
        assert_eq!(
            target,
            vec![
                (
                    1,
                    "Variable 'tenant' is protected and cannot be set by a secret (.env file or RQ__ environment variable)".to_string()
                ),
                (
                    0,
                    "Variable 'base_url' is protected and cannot be set by a secret (.env file or RQ__ environment variable)".to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_protected_variable_without_value_must_be_set_by_an_environment() {
        let mut protected = protected_host();
        protected[0].has_value = false;
        let target = VariableContext::builder()
            .protected_variables(protected)
            .build();
        assert!(target.must_be_set_by_environment("host"));
    }
}
