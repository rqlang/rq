pub mod models;
#[cfg(feature = "native")]
use crate::native;

use crate::client::models::ReferenceLocation;
use crate::client::models::{
    OverrideCheck, PreparedAuth, PreparedRequest, RequestDetails, RequestExecutionResult,
    RequestInfo, RequestTarget, VariableEntry, ViewTarget,
};
use crate::error::RqError;
use crate::http::HttpClient;
use crate::lint::{lint_rq_file, LintDiagnostic, LintScope, WorkspaceCollector, WorkspaceFile};
use crate::logger::Logger;
use crate::response_body::{OutputTarget, ResponseBody};
use crate::syntax::auth::Config as AuthConfig;
use crate::syntax::error::SyntaxError;
use crate::syntax::parse_result::{
    AuthLocation, RequestScope, RequestWithVariables, RequiredVariable,
};
use crate::syntax::resolve::{
    find_request_scoped_references, find_required_declaration, referenced_variable_names,
    variable_dependencies, SourcePosition,
};
use crate::syntax::types::SlotValue;
use crate::syntax::variable_context::{VariableContext, VariableContextBuilder};
use crate::syntax::{Fs, Request, RqFile, SecretProvider, Variable, VariableValue};

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

type AuthDetails = (
    String,
    String,
    HashMap<String, String>,
    String,
    usize,
    usize,
);

const AUTH_TOKEN_VARIABLE: &str = "auth_token";

struct SourceRoot {
    path: String,
    real: String,
}

#[derive(Default)]
struct SourceTargets {
    output: Option<OutputTarget>,
    view: Option<ViewTarget>,
}

pub struct RqClient {
    fs: Arc<dyn Fs>,
    secrets: Arc<dyn SecretProvider>,
    http: Arc<dyn HttpClient>,
}

impl RqClient {
    pub fn new(
        fs: Arc<dyn Fs>,
        secrets: Arc<dyn SecretProvider>,
        http: Arc<dyn HttpClient>,
    ) -> Self {
        Self { fs, secrets, http }
    }

    pub async fn run(
        &self,
        target: RequestTarget<'_>,
        environment: Option<&str>,
        variables: &[String],
        warn: &dyn Fn(&[RqError]),
        confirm: &dyn Fn(&PreparedRequest) -> Result<(), RqError>,
        output: Option<&str>,
    ) -> Result<RequestExecutionResult, RqError> {
        let prepared = self.prepare_target(target, environment, variables, warn, output)?;
        if prepared.confirmation_required {
            confirm(&prepared)?;
        }
        let authorized = Self::authorize(prepared).await?;
        Self::log_sent_request(
            authorized.request.method.as_str(),
            &authorized.request.url,
            &authorized.request.headers,
            authorized.request.body.as_deref(),
        );
        let output = authorized.output.clone();

        let start_time = Instant::now();
        let response = self
            .http
            .execute(&authorized.request, authorized.timeout)
            .await?;
        let elapsed = start_time.elapsed();
        Self::log_received_response(response.status, &response.headers, elapsed.as_millis());

        let request = authorized.request;
        let routed = ResponseBody::route(
            &response.headers,
            response.body,
            &request.name,
            response.status,
            output.as_ref(),
        );
        let result = RequestExecutionResult {
            request_name: request.name,
            method: request.method.as_str().to_string(),
            url: request.url,
            status: response.status,
            elapsed_ms: elapsed.as_millis() as u64,
            request_headers: request.headers.into_iter().collect(),
            response_headers: response.headers,
            body: routed.body,
            output_skipped: routed.output_skipped,
        };
        Ok(result)
    }

    pub fn list_requests(
        &self,
        source_path: &Path,
    ) -> Result<(Vec<RequestInfo>, Vec<RqError>), RqError> {
        self.log_source(source_path);
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let (rq_files, parse_errors) = if self.fs.is_file(source_path) {
            let rq_file = self.load_rq_file(source_path)?;
            (vec![rq_file], vec![])
        } else {
            let mut rq_files = Vec::new();
            let parse_errors = self.collect_rq_files_parsed(source_path, &mut rq_files)?;
            (rq_files, parse_errors)
        };

        let mut requests: Vec<RequestInfo> = rq_files
            .iter()
            .flat_map(|rq_file| {
                rq_file
                    .requests
                    .iter()
                    .map(move |req_with_vars| Self::request_info(rq_file, &req_with_vars.request))
            })
            .collect();

        requests.sort_by(|a, b| a.name.cmp(&b.name));

        Ok((requests, parse_errors))
    }

    pub fn get_request_details(
        &self,
        target: RequestTarget,
        environment: Option<&str>,
        interpolate_variables: bool,
        skip_required_variables: bool,
        variables: &[String],
    ) -> Result<(RequestDetails, Vec<RqError>), RqError> {
        let source_path = target.source;
        self.log_source(source_path);
        let (rq_file, req_with_vars, warnings) = self.load_request(target)?;
        let confirmation_required =
            Self::confirmation_required(&rq_file, &req_with_vars.request, environment);

        Self::require_environment(&rq_file, environment)?;
        let cli_vars = Self::parse_cli_variables(variables)?;

        if !interpolate_variables {
            let auth_name = Self::auth_name_of(&req_with_vars.request);
            let auth_type = auth_name
                .and_then(|name| rq_file.auth_providers.get(name))
                .map(|config| config.auth_type.as_str().to_string());
            let auth_name = auth_name.map(str::to_string);
            let targets = self.source_targets(&req_with_vars.request, source_path);
            let details = Self::request_details(
                req_with_vars.request,
                auth_name,
                auth_type,
                &rq_file,
                confirmation_required,
                targets,
            );
            return Ok((details, warnings));
        }

        let RequestWithVariables {
            request,
            endpoint_variables,
            request_variables,
        } = req_with_vars;
        let file_context = self.file_context(&rq_file, source_path, environment);
        let mut context = Self::request_context(
            &file_context,
            endpoint_variables,
            request_variables,
            cli_vars,
        );
        Self::reject_protection_violations(&context)?;
        if skip_required_variables {
            let defined = context.as_map();
            let placeholders = Self::empty_variables(
                request
                    .required_names()
                    .filter(|name| !defined.contains_key(name.as_str())),
            );
            context.cli_variables.extend(placeholders);
        }

        let search_paths = Self::build_search_paths(
            &request,
            &rq_file.path,
            &rq_file.imported_files,
            &self.env_file_path(source_path),
        );
        let resolved = self.resolve_request(request, &context, &search_paths, environment)?;
        let auth_config = Self::auth_config_of(&rq_file, &resolved)?;
        let auth_name = auth_config.map(|config| config.name.clone());
        let auth_type = auth_config.map(|config| config.auth_type.as_str().to_string());
        let targets = self.source_targets(&resolved, source_path);

        let details = Self::request_details(
            resolved,
            auth_name,
            auth_type,
            &rq_file,
            confirmation_required,
            targets,
        );
        Ok((details, warnings))
    }

    pub fn prepare_request(
        &self,
        target: RequestTarget,
        environment: Option<&str>,
        variables: &[String],
    ) -> Result<PreparedRequest, RqError> {
        self.prepare_target(target, environment, variables, &|_| {}, None)
    }

    pub fn check_overrides(
        &self,
        target: RequestTarget,
        environment: Option<&str>,
        variables: &[String],
    ) -> Result<OverrideCheck, RqError> {
        let cli_vars = Self::parse_cli_variables(variables)?;
        Self::reject_templated_values(&cli_vars)?;
        let (rq_file, req_with_vars, _) = self.load_request(target)?;
        let request = req_with_vars.request;
        let (kept, overrides): (Vec<_>, Vec<_>) = variables
            .iter()
            .zip(&cli_vars)
            .partition(|(_, variable)| request.requires(&variable.name));
        let kept: Vec<String> = kept.into_iter().map(|(kv, _)| kv.clone()).collect();
        let prepared = self.prepare_request(target, environment, variables)?;
        let used = Self::variables_used(&rq_file, &request, &prepared);
        let unused = overrides
            .iter()
            .map(|(_, variable)| variable.name.clone())
            .filter(|name| name != AUTH_TOKEN_VARIABLE && !used.contains(name))
            .filter(|name| {
                !self.override_changes_request(target, environment, variables, name, &prepared)
            })
            .collect();
        let needs_consent = !overrides.is_empty()
            && self
                .prepare_request(target, environment, &kept)
                .map_or(true, |baseline| {
                    Self::redirects_or_reauthorizes(&baseline, &prepared)
                });
        Ok(OverrideCheck {
            used,
            unused,
            needs_consent,
        })
    }

    pub fn list_auth(
        &self,
        source_path: &Path,
    ) -> Result<(Vec<crate::client::models::AuthListEntry>, Vec<RqError>), RqError> {
        self.log_source(source_path);
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let mut auth_map = HashMap::new();
        let parse_errors = if self.fs.is_file(source_path) {
            self.collect_auth_entries_from_paths(
                &self.collect_import_closure(source_path),
                &mut auth_map,
            )
        } else {
            self.collect_auth_entries(source_path, &mut auth_map)?
        };

        let mut auth_list: Vec<crate::client::models::AuthListEntry> = auth_map
            .into_iter()
            .map(|(name, (auth_type, _file, _line, _character))| {
                crate::client::models::AuthListEntry { name, auth_type }
            })
            .collect();
        auth_list.sort();

        Ok((auth_list, parse_errors))
    }

    pub fn get_auth_details(
        &self,
        source_path: &Path,
        auth_name: &str,
        environment: Option<&str>,
        interpolate_variables: bool,
    ) -> Result<AuthDetails, RqError> {
        self.log_source(source_path);
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        if !self.fs.is_dir(source_path) {
            return Err(RqError::NotADirectory(source_path.display().to_string()));
        }

        let (mut auth_provider, file_path) = self
            .find_auth_provider(source_path, auth_name)?
            .ok_or_else(|| {
                RqError::Validation(format!("Auth configuration '{auth_name}' not found"))
            })?;

        let auth_file = crate::paths::clean_path(&auth_provider.file_path);
        let auth_line = auth_provider.line;
        let auth_character = auth_provider.character;

        auth_provider.apply_defaults();

        if !interpolate_variables {
            let auth_type_str = auth_provider.auth_type.as_str().to_string();
            let fields: HashMap<String, String> = auth_provider
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), v.value.clone()))
                .collect();
            return Ok((
                auth_name.to_string(),
                auth_type_str,
                fields,
                auth_file,
                auth_line,
                auth_character,
            ));
        }

        let rq_file = self.load_rq_file(&file_path)?;
        Self::require_environment(&rq_file, environment)?;
        let context = self
            .file_context(&rq_file, source_path, environment)
            .build();

        let mut source_files = vec![file_path.clone()];
        source_files.extend(rq_file.imported_files.iter().cloned());
        let env_path = self.env_file_path(source_path);
        if self.fs.exists(&env_path) {
            source_files.push(env_path);
        }

        let config = crate::syntax::resolve::resolve_auth_provider(
            auth_provider,
            &context,
            &source_files,
            &*self.fs,
        )?;

        self.validate_resolved_auth(&config)?;

        let auth_type_str = match config.auth_type {
            crate::syntax::auth::AuthType::Bearer => "bearer",
            crate::syntax::auth::AuthType::OAuth2AuthorizationCode => "oauth2_authorization_code",
            crate::syntax::auth::AuthType::OAuth2ClientCredentials => "oauth2_client_credentials",
            crate::syntax::auth::AuthType::OAuth2Implicit => "oauth2_implicit",
        };

        Ok((
            config.name.clone(),
            auth_type_str.to_string(),
            config
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), v.value.clone()))
                .collect(),
            auth_file,
            auth_line,
            auth_character,
        ))
    }

    pub fn list_environments(&self, source_path: &Path) -> Result<Vec<String>, RqError> {
        self.log_source(source_path);
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let mut env_names = HashSet::new();

        if self.fs.is_file(source_path) {
            if let Ok(rq_file) = self.load_rq_file(source_path) {
                for env_name in rq_file.environments.keys() {
                    env_names.insert(env_name.clone());
                }
            }
        } else if self.fs.is_dir(source_path) {
            self.collect_environment_names(source_path, &mut env_names)?;
        } else {
            return Err(RqError::NotADirectory(source_path.display().to_string()));
        }

        let mut env_list: Vec<String> = env_names.into_iter().collect();
        env_list.sort();

        Ok(env_list)
    }

    pub fn list_environments_with_locations(
        &self,
        source_path: &Path,
    ) -> Result<(Vec<crate::client::models::EnvironmentEntry>, Vec<RqError>), RqError> {
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let mut seen = HashSet::new();
        let mut entries: Vec<crate::client::models::EnvironmentEntry> = Vec::new();

        let mut paths = Vec::new();
        if self.fs.is_file(source_path) {
            paths.push(source_path.to_path_buf());
        } else if self.fs.is_dir(source_path) {
            paths = self.discover_rq_files(source_path)?;
        } else {
            return Err(RqError::NotADirectory(source_path.display().to_string()));
        }

        let mut parse_errors = Vec::new();
        for path in paths {
            let rq_file = match self.load_rq_file(&path) {
                Ok(rq_file) => rq_file,
                Err(error) => {
                    parse_errors.push(error);
                    continue;
                }
            };
            for (name, (file, line, character)) in &rq_file.environment_locations {
                if seen.insert(name.clone()) {
                    entries.push(crate::client::models::EnvironmentEntry {
                        name: name.clone(),
                        file: crate::paths::clean_path_str(file).to_string(),
                        line: *line,
                        character: *character,
                        color: rq_file.environment_colors.get(name).copied(),
                    });
                }
            }
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok((entries, parse_errors))
    }

    pub fn get_environment(
        &self,
        source_path: &Path,
        name: &str,
    ) -> Result<crate::client::models::EnvironmentEntry, RqError> {
        let (entries, _) = self.list_environments_with_locations(source_path)?;
        entries
            .into_iter()
            .find(|e| e.name == name)
            .ok_or_else(|| RqError::Validation(format!("Environment '{name}' not found")))
    }

    pub fn list_endpoints(
        &self,
        source_path: &Path,
    ) -> Result<Vec<crate::client::models::EndpointEntry>, RqError> {
        let mut seen = HashSet::new();
        let mut entries: Vec<crate::client::models::EndpointEntry> = Vec::new();

        let paths: Vec<PathBuf> = if self.fs.is_file(source_path) {
            self.collect_import_closure(source_path)
        } else {
            self.collect_paths(source_path)?
        };

        for path in &paths {
            if let Some(rq_file) = self.load_rq_file_lenient(path) {
                for (name, ep) in &rq_file.endpoints {
                    if seen.insert(name.clone()) {
                        let file = ep
                            .source_path
                            .as_deref()
                            .map(crate::paths::clean_path_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| crate::paths::clean_path(&rq_file.path));
                        entries.push(crate::client::models::EndpointEntry {
                            name: name.clone(),
                            file,
                            line: ep.line,
                            character: ep.character,
                            is_template: ep.is_template,
                        });
                    }
                }
            }
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    pub fn get_endpoint(
        &self,
        source_path: &Path,
        name: &str,
        scope_file: Option<&Path>,
    ) -> Result<crate::client::models::EndpointEntry, RqError> {
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let paths = self.resolution_paths(source_path, scope_file)?;
        for path in &paths {
            if let Ok(rq_file) = self.load_rq_file(path) {
                if let Some(ep) = rq_file.endpoints.get(name) {
                    let file = ep
                        .source_path
                        .as_deref()
                        .map(crate::paths::clean_path_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| crate::paths::clean_path(&rq_file.path));
                    return Ok(crate::client::models::EndpointEntry {
                        name: name.to_string(),
                        file,
                        line: ep.line,
                        character: ep.character,
                        is_template: ep.is_template,
                    });
                }
            }
        }

        Err(RqError::Validation(format!("Endpoint '{name}' not found")))
    }

    pub fn list_variables(
        &self,
        source_path: &Path,
        environment: Option<&str>,
    ) -> Result<Vec<VariableEntry>, RqError> {
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let paths = self.resolution_paths(source_path, None)?;
        Ok(self.collect_variable_entries(&paths, environment))
    }

    pub fn get_variable(
        &self,
        source_path: &Path,
        name: &str,
        environment: Option<&str>,
        interpolate_variables: bool,
        scope_file: Option<&Path>,
    ) -> Result<VariableEntry, RqError> {
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let (rq_file, entry) =
            self.find_variable_entry(source_path, scope_file, name, environment)?;

        if !interpolate_variables {
            return Ok(entry);
        }

        let context = self
            .file_context(&rq_file, source_path, environment)
            .build();

        let raw_value = match context.declared_value(name) {
            Some(VariableValue::String(s)) => s.clone(),
            Some(VariableValue::Reference(r)) => format!("{{{{{r}}}}}"),
            _ => return Ok(entry),
        };

        let mut source_files: Vec<PathBuf> = std::iter::once(rq_file.path.clone())
            .chain(rq_file.imported_files.iter().cloned())
            .collect();
        let env_path = self.env_file_path(source_path);
        if self.fs.exists(&env_path) {
            source_files.push(env_path);
        }

        let resolved =
            crate::syntax::resolve::resolve_string(&raw_value, &context, &source_files, &*self.fs)
                .map_err(|e| RqError::Generic(e.to_string()))?;

        Ok(VariableEntry {
            value: resolved,
            ..entry
        })
    }

    pub fn get_required_variable(
        &self,
        scope_file: &Path,
        position: (usize, usize),
        name: &str,
    ) -> Option<VariableEntry> {
        let (line, character) = position;
        let at = SourcePosition {
            file: scope_file,
            line,
            character,
        };
        let scopes = self.request_scopes(&[scope_file.to_path_buf()]);
        let (scope, required) = find_required_declaration(&*self.fs, &at, &scopes, name)?;
        Some(Self::required_entry(&scope.source_path, required))
    }

    pub fn list_variable_references(
        &self,
        source_path: &Path,
        name: &str,
        scope_file: Option<&Path>,
        position: Option<(usize, usize)>,
    ) -> Result<Vec<ReferenceLocation>, RqError> {
        let at = scope_file
            .zip(position)
            .map(|(file, (line, character))| SourcePosition {
                file,
                line,
                character,
            });
        if let Some(at) = at {
            let scopes = self.request_scopes(&[at.file.to_path_buf()]);
            if let Some(scoped) = find_request_scoped_references(&*self.fs, &at, &scopes, name) {
                let file = crate::paths::clean_path(at.file);
                return Ok(scoped
                    .into_iter()
                    .map(|reference| ReferenceLocation {
                        file: file.clone(),
                        line: reference.line,
                        character: reference.character,
                        shared: reference.shared,
                    })
                    .collect());
            }
        }
        let paths = self.reference_paths(source_path, scope_file, |closure| {
            self.variable_definition_file(closure, name)
        })?;
        let scopes = self.request_scopes(&paths);
        let refs =
            crate::syntax::resolve::find_all_variable_references(&*self.fs, &paths, &scopes, name);
        Ok(Self::reference_locations(refs))
    }

    pub fn list_endpoint_references(
        &self,
        source_path: &Path,
        name: &str,
        scope_file: Option<&Path>,
    ) -> Result<Vec<ReferenceLocation>, RqError> {
        let paths = self.reference_paths(source_path, scope_file, |closure| {
            self.endpoint_definition_file(closure, name)
        })?;
        let refs = crate::syntax::resolve::find_all_endpoint_references(&*self.fs, &paths, name);
        Ok(Self::reference_locations(refs))
    }

    pub fn check_path(&self, path: &Path, env_name: Option<&str>) -> Result<Vec<RqError>, RqError> {
        self.check_path_in(path, path, env_name)
    }

    pub fn check_path_in(
        &self,
        path: &Path,
        source: &Path,
        env_name: Option<&str>,
    ) -> Result<Vec<RqError>, RqError> {
        self.log_source(path);
        let source_path = if self.fs.is_file(path) {
            path.parent().unwrap_or(path)
        } else {
            path
        };

        if self.fs.is_file(path) {
            let mut errors = Vec::new();
            match self.load_rq_file_reporting_all(path) {
                Ok(rq_file) => {
                    errors.extend(self.check_variables(&rq_file, source_path, env_name));
                    errors.extend(self.check_auth_references(&rq_file));
                    errors.extend(self.check_views(&rq_file, source));
                }
                Err(load_errors) => errors.extend(load_errors),
            }
            let errors = Self::dedup_syntax_errors(errors);
            Self::log_check_summary(1, &errors);
            return Ok(errors);
        }
        if !self.fs.is_dir(path) {
            return Err(RqError::DirectoryNotFound(path.display().to_string()));
        }
        let mut rq_files = Vec::new();
        let (mut errors, failed_files) =
            self.collect_rq_files_reporting_all(path, &mut rq_files)?;
        let file_count = rq_files.len() + failed_files;
        for rq_file in &rq_files {
            errors.extend(self.check_variables(rq_file, source_path, env_name));
            errors.extend(self.check_auth_references(rq_file));
            errors.extend(self.check_views(rq_file, source));
        }
        let errors = Self::dedup_syntax_errors(errors);
        Self::log_check_summary(file_count, &errors);
        Ok(errors)
    }

    pub fn check_source(
        &self,
        source: &str,
        path: &Path,
        env_name: Option<&str>,
    ) -> Result<Vec<RqError>, RqError> {
        let source_path = path.parent().unwrap_or(path);
        let mut errors = Vec::new();
        match Self::parse_content(path.to_path_buf(), source, &*self.fs) {
            Ok(rq_file) => {
                errors.extend(self.check_variables(&rq_file, source_path, env_name));
                errors.extend(self.check_auth_references(&rq_file));
                errors.extend(self.check_views(&rq_file, source_path));
            }
            Err(load_errors) => errors.extend(load_errors),
        }
        Ok(Self::dedup_syntax_errors(errors))
    }

    pub fn lint_path(&self, path: &Path, scope: LintScope) -> Result<Vec<LintDiagnostic>, RqError> {
        let (targets, workspace) = if self.fs.is_file(path) {
            let workspace = match scope {
                LintScope::SourceOnly => Vec::new(),
                LintScope::SourceDirectory => {
                    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
                    self.read_workspace_files(parent.unwrap_or(Path::new(".")))?
                }
            };
            (vec![path.to_path_buf()], workspace)
        } else if self.fs.is_dir(path) {
            let targets = self.discover_rq_files(path)?;
            let workspace = self.parse_workspace_files(&targets);
            (targets, workspace)
        } else {
            return Err(RqError::DirectoryNotFound(path.display().to_string()));
        };
        let diagnostics: Vec<LintDiagnostic> = targets
            .iter()
            .flat_map(|target| self.lint_file(target, &workspace))
            .collect();
        Logger::debug(&format!(
            "* Linted {} file(s): {} warning(s)",
            targets.len(),
            diagnostics.len()
        ));
        Ok(diagnostics)
    }

    pub fn log_sent_request(
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) {
        if !Logger::is_debug_enabled() {
            return;
        }
        Logger::debug(&format!("> {method} {url}"));
        for (name, value) in headers {
            Logger::debug(&format!(
                "> {name}: {}",
                Logger::mask_header_value(name, value)
            ));
        }
        if let Some(body) = body {
            Logger::debug(">");
            Logger::debug(&format!("> {body}"));
        }
    }

    pub fn log_received_response(status: u16, headers: &HashMap<String, String>, elapsed_ms: u128) {
        if !Logger::is_debug_enabled() {
            return;
        }
        let reason = reqwest::StatusCode::from_u16(status)
            .ok()
            .and_then(|status| status.canonical_reason())
            .map(|reason| format!(" {reason}"))
            .unwrap_or_default();
        Logger::debug(&format!("< {status}{reason} ({elapsed_ms} ms)"));
        let mut headers: Vec<_> = headers.iter().collect();
        headers.sort();
        for (name, value) in headers {
            Logger::debug(&format!(
                "< {name}: {}",
                Logger::mask_header_value(name, value)
            ));
        }
    }

    fn load_rq_file(&self, path: &Path) -> Result<RqFile, RqError> {
        self.load_rq_file_reporting_all(path)
            .map_err(Self::first_error)
    }

    fn load_rq_file_reporting_all(&self, path: &Path) -> Result<RqFile, Vec<RqError>> {
        let result = self.parse_rq_file(path);
        match &result {
            Ok(rq_file) => Self::log_parsed(rq_file),
            Err(errors) => Logger::debug(&format!(
                "* Failed to load {}: {}",
                crate::paths::clean_path(path),
                Self::first_message(errors)
            )),
        }
        result
    }

    fn log_parsed(rq_file: &RqFile) {
        if !Logger::is_debug_enabled() {
            return;
        }
        let imports: Vec<String> = rq_file
            .imported_files
            .iter()
            .map(|path| crate::paths::clean_path(path))
            .collect();
        let imports = if imports.is_empty() {
            "no imports".to_string()
        } else {
            format!("imports: {}", imports.join(", "))
        };
        Logger::debug(&format!(
            "* Parsed {} ({imports})",
            crate::paths::clean_path(&rq_file.path)
        ));
    }

    fn discover_rq_files(&self, dir: &Path) -> Result<Vec<PathBuf>, RqError> {
        let mut paths = Vec::new();
        self.collect_rq_paths(dir, &mut paths)?;
        Logger::debug(&format!(
            "* Found {} .rq file(s) in {}",
            paths.len(),
            crate::paths::clean_path(dir)
        ));
        Ok(paths)
    }

    fn log_variable_sources(
        request: &Request,
        context: &crate::syntax::variable_context::VariableContext,
        environment: Option<&str>,
    ) {
        if !Logger::is_debug_enabled() {
            return;
        }
        let mut pending: Vec<String> = Self::request_texts(request)
            .iter()
            .flat_map(|text| referenced_variable_names(text))
            .chain(request.headers_var.clone())
            .collect();
        let values = context.as_map();
        let mut seen = HashSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let source = match (context.source_of(&name), environment) {
                (Some("env"), Some(env_name)) => format!("env:{env_name}"),
                (Some(level), _) => level.to_string(),
                (None, _) => "unresolved".to_string(),
            };
            Logger::debug(&format!("* Variable {name} from {source}"));
            if let Some(value) = values.get(name.as_str()) {
                pending.extend(Self::referenced_names_in_value(value));
            }
        }
    }

    fn request_texts(request: &Request) -> Vec<&str> {
        let mut texts = vec![request.url.as_str()];
        for (name, value) in &request.headers {
            texts.push(name);
            texts.push(value);
        }
        texts.extend(request.body.as_deref());
        texts.extend(request.timeout.as_deref());
        texts.extend(request.auth.as_deref());
        texts
    }

    fn referenced_names_in_value(value: &VariableValue) -> Vec<String> {
        match value {
            VariableValue::String(text) | VariableValue::Json(text) => {
                crate::syntax::resolve::referenced_variable_names(text)
            }
            VariableValue::Reference(name) => vec![name.clone()],
            VariableValue::Headers(pairs) => pairs
                .iter()
                .flat_map(|(_, v)| crate::syntax::resolve::referenced_variable_names(v))
                .collect(),
            VariableValue::SystemFunction { .. } => Vec::new(),
        }
    }

    fn log_check_summary(file_count: usize, errors: &[RqError]) {
        Logger::debug(&format!(
            "* Checked {file_count} file(s): {} error(s)",
            errors.len()
        ));
    }

    fn log_environment(env_name: &str, file: &Path, vars: &[Variable]) {
        let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        Logger::debug(&format!(
            "* Environment '{env_name}' for {}: {}",
            crate::paths::clean_path(file),
            names.join(", ")
        ));
    }

    fn log_source(&self, source_path: &Path) {
        let kind = if self.fs.is_file(source_path) {
            "file"
        } else if self.fs.is_dir(source_path) {
            "directory"
        } else {
            "not found"
        };
        Logger::debug(&format!(
            "* Source: {} ({kind})",
            crate::paths::clean_path(source_path)
        ));
    }

    fn parse_rq_file(&self, path: &Path) -> Result<RqFile, Vec<RqError>> {
        let canonical = self
            .fs
            .canonicalize(path)
            .map_err(|e| vec![RqError::Generic(e)])?;
        let content = self.fs.read(&canonical).map_err(|e| {
            vec![RqError::Generic(format!(
                "Failed to read {}: {e}",
                crate::paths::clean_path(&canonical)
            ))]
        })?;
        Self::parse_content(canonical, &content, &*self.fs)
    }

    fn parse_content(path: PathBuf, content: &str, fs: &dyn Fs) -> Result<RqFile, Vec<RqError>> {
        let (rq_file, protection_errors) =
            RqFile::from_content_with_protection_errors(path, content, fs)
                .map_err(|e| vec![Self::map_parse_error(e)])?;
        if protection_errors.is_empty() {
            Ok(rq_file)
        } else {
            Err(protection_errors.into_iter().map(RqError::Syntax).collect())
        }
    }

    fn first_error(errors: Vec<RqError>) -> RqError {
        errors
            .into_iter()
            .next()
            .unwrap_or_else(|| RqError::Generic("Failed to load file".to_string()))
    }

    fn first_message(errors: &[RqError]) -> String {
        errors.first().map(|e| e.to_string()).unwrap_or_default()
    }

    fn read_workspace_files(&self, root: &Path) -> Result<Vec<WorkspaceFile>, RqError> {
        Ok(self.parse_workspace_files(&crate::paths::walk_rq_files(&*self.fs, root)?))
    }

    fn parse_workspace_files(&self, paths: &[PathBuf]) -> Vec<WorkspaceFile> {
        paths
            .iter()
            .filter_map(|path| {
                let canonical = self.fs.canonicalize(path).ok()?;
                let content = self.fs.read(&canonical).ok()?;
                Some(WorkspaceFile::parse(&canonical, &content, &*self.fs))
            })
            .collect()
    }

    fn lint_file(&self, target: &Path, workspace: &[WorkspaceFile]) -> Vec<LintDiagnostic> {
        let Ok(canonical) = self.fs.canonicalize(target) else {
            return Vec::new();
        };
        let Ok(source) = self.fs.read(&canonical) else {
            return Vec::new();
        };
        let Ok(rq_file) = RqFile::from_content(canonical.clone(), &source, &*self.fs) else {
            return Vec::new();
        };
        let mut collector = WorkspaceCollector::new(&rq_file);
        for file in workspace.iter().filter(|file| file.path != canonical) {
            collector.absorb_file(file);
        }
        let (workspace_requests, workspace_endpoints) = collector.finish();
        let display_path = crate::paths::clean_path(&canonical);
        lint_rq_file(
            &rq_file,
            &source,
            &display_path,
            &workspace_requests,
            &workspace_endpoints,
        )
        .diagnostics
        .into_iter()
        .map(|diagnostic| LintDiagnostic {
            file: diagnostic
                .file
                .clone()
                .or_else(|| Some(display_path.clone())),
            ..diagnostic
        })
        .collect()
    }

    fn map_parse_error(error: Box<dyn std::error::Error>) -> RqError {
        if let Some(syntax_err) = error.downcast_ref::<crate::syntax::error::SyntaxError>() {
            RqError::Syntax(syntax_err.clone())
        } else {
            RqError::Generic(error.to_string())
        }
    }

    fn load_rq_file_lenient(&self, path: &Path) -> Option<RqFile> {
        let canonical = self.fs.canonicalize(path).ok()?;
        let content = self.fs.read(&canonical).ok()?;
        Some(RqFile::from_content_lenient(canonical, &content, &*self.fs))
    }

    fn reject_mistyped_slots(
        request: &Request,
        context: &crate::syntax::variable_context::VariableContext,
    ) -> Result<(), RqError> {
        match crate::syntax::resolve::collect_slot_type_errors(
            &request.slot_bindings,
            request.source_path.as_deref(),
            context,
        )
        .into_iter()
        .next()
        {
            Some(error) => Err(RqError::Syntax(error)),
            None => Ok(()),
        }
    }

    fn apply_request_defaults(mut request: Request) -> Result<Request, RqError> {
        if !request
            .headers
            .iter()
            .any(|(k, _)| k.to_lowercase() == "user-agent")
        {
            request.headers.push((
                "user-agent".to_string(),
                format!("rq/{}", crate::version::app_version()),
            ));
        }

        let sends_json = request.body.is_some()
            && request.body_type == Some(crate::syntax::types::ValueType::Json);
        if sends_json
            && !request
                .headers
                .iter()
                .any(|(k, _)| k.to_lowercase() == "content-type")
        {
            request
                .headers
                .push(("content-type".to_string(), "application/json".to_string()));
        }

        Ok(request)
    }

    fn collect_variable_entries(
        &self,
        paths: &[PathBuf],
        environment: Option<&str>,
    ) -> Vec<VariableEntry> {
        let mut seen = HashSet::new();
        let mut entries: Vec<VariableEntry> = paths
            .iter()
            .filter_map(|path| self.load_rq_file_lenient(path))
            .flat_map(|rq_file| Self::variable_entries_of(&rq_file, environment))
            .filter(|entry| seen.insert(entry.name.clone()))
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }

    fn variable_entries_of(rq_file: &RqFile, environment: Option<&str>) -> Vec<VariableEntry> {
        let mut seen = HashSet::new();
        let mut entries: Vec<VariableEntry> = Vec::new();
        let let_values: HashMap<&str, &VariableValue> = rq_file
            .file_variables
            .iter()
            .map(|v| (v.name.as_str(), &v.value))
            .collect();

        if let Some(env_name) = environment {
            if let Some(key_map) = rq_file.env_variable_locations.get(env_name) {
                let env_values: HashMap<&str, &VariableValue> = rq_file
                    .environments
                    .get(env_name)
                    .map(|vars| vars.iter().map(|v| (v.name.as_str(), &v.value)).collect())
                    .unwrap_or_default();

                for (var_name, (file, line, character)) in key_map {
                    if seen.insert(var_name.clone()) {
                        let value = env_values
                            .get(var_name.as_str())
                            .map(|v| v.display())
                            .unwrap_or_default();
                        entries.push(VariableEntry {
                            name: var_name.clone(),
                            value,
                            file: crate::paths::clean_path_str(file).to_string(),
                            line: *line,
                            character: *character,
                            source: format!("env:{env_name}"),
                        });
                    }
                }
            }
        }
        for (var_name, (file, line, character)) in &rq_file.let_variable_locations {
            if seen.insert(var_name.clone()) {
                let value = let_values
                    .get(var_name.as_str())
                    .map(|v| v.display())
                    .unwrap_or_default();
                entries.push(VariableEntry {
                    name: var_name.clone(),
                    value,
                    file: crate::paths::clean_path_str(file).to_string(),
                    line: *line,
                    character: *character,
                    source: Self::declaration_source(rq_file, var_name).to_string(),
                });
            }
        }
        for (file, required) in Self::required_variables_of(rq_file) {
            if seen.insert(required.name.clone()) {
                entries.push(Self::required_entry(file, required));
            }
        }
        entries
    }

    fn declaration_source(rq_file: &RqFile, name: &str) -> &'static str {
        if rq_file.is_protected(name) {
            "protected"
        } else {
            "let"
        }
    }

    fn required_entry(file: &str, required: &RequiredVariable) -> VariableEntry {
        VariableEntry {
            name: required.name.clone(),
            value: String::new(),
            file: crate::paths::clean_path_str(file).to_string(),
            line: required.line,
            character: required.character,
            source: "required".to_string(),
        }
    }

    fn required_variables_of(rq_file: &RqFile) -> impl Iterator<Item = (&str, &RequiredVariable)> {
        rq_file.requests.iter().flat_map(|req_with_vars| {
            let file = req_with_vars
                .request
                .source_path
                .as_deref()
                .unwrap_or_default();
            req_with_vars
                .request
                .required_variables
                .iter()
                .map(move |required| (file, required))
        })
    }

    fn find_variable_entry(
        &self,
        source_path: &Path,
        scope_file: Option<&Path>,
        name: &str,
        environment: Option<&str>,
    ) -> Result<(RqFile, VariableEntry), RqError> {
        let candidates = match scope_file {
            Some(file) if self.fs.is_file(file) => vec![file.to_path_buf()],
            _ if self.fs.is_file(source_path) => vec![source_path.to_path_buf()],
            _ => self.collect_paths(source_path)?,
        };
        candidates
            .iter()
            .filter_map(|path| self.load_rq_file_lenient(path))
            .find_map(|rq_file| {
                Self::variable_entries_of(&rq_file, environment)
                    .into_iter()
                    .find(|e| e.name == name)
                    .map(|entry| (rq_file, entry))
            })
            .ok_or_else(|| RqError::Validation(format!("Variable '{name}' not found")))
    }

    fn prepare_target(
        &self,
        target: RequestTarget,
        environment: Option<&str>,
        variables: &[String],
        warn: &dyn Fn(&[RqError]),
        output: Option<&str>,
    ) -> Result<PreparedRequest, RqError> {
        let source_path = target.source;
        self.log_source(source_path);
        let (rq_file, mut req_with_vars, warnings) = self.load_request(target)?;
        warn(&warnings);
        if output.is_some() {
            req_with_vars.request.output.clear();
        }
        Self::require_environment(&rq_file, environment)?;
        let file_context = self.file_context(&rq_file, source_path, environment);
        let cli_vars = Self::parse_cli_variables(variables)?;
        let prepared = self.prepare(
            &rq_file,
            &file_context,
            req_with_vars,
            cli_vars,
            source_path,
            environment,
        )?;
        let targets = self.source_targets(&prepared.request, source_path);
        Ok(PreparedRequest {
            output: output.map(OutputTarget::chosen).or(targets.output),
            view: targets.view,
            ..prepared
        })
    }

    fn load_request(
        &self,
        target: RequestTarget,
    ) -> Result<(RqFile, RequestWithVariables, Vec<RqError>), RqError> {
        let request_name = target.name;
        let request_source = target
            .scope_file
            .filter(|file| self.fs.is_file(file))
            .unwrap_or(target.source);
        let (mut rq_file, warnings) =
            self.load_rq_file_with_request(request_source, request_name)?;
        let req_with_vars = std::mem::take(&mut rq_file.requests)
            .into_iter()
            .find(|r| r.request.name == request_name)
            .ok_or_else(|| RqError::RequestNotFound(request_name.to_string()))?;
        Logger::debug(&format!(
            "* Request '{request_name}' from {}",
            crate::paths::clean_path(&rq_file.path)
        ));
        Ok((rq_file, req_with_vars, warnings))
    }

    fn prepare(
        &self,
        rq_file: &RqFile,
        file_context: &VariableContextBuilder,
        req_with_vars: RequestWithVariables,
        cli_vars: Vec<Variable>,
        source_path: &Path,
        environment: Option<&str>,
    ) -> Result<PreparedRequest, RqError> {
        let RequestWithVariables {
            request,
            endpoint_variables,
            request_variables,
        } = req_with_vars;
        let context = Self::request_context(
            file_context,
            endpoint_variables,
            request_variables,
            cli_vars,
        );
        Self::reject_protection_violations(&context)?;
        Self::require_runtime_variables(&request, &context.cli_variables)?;
        let search_paths = Self::build_search_paths(
            &request,
            &rq_file.path,
            &rq_file.imported_files,
            &self.env_file_path(source_path),
        );
        let resolved = self.resolve_request(request, &context, &search_paths, environment)?;
        let (authorized, auth) = self.apply_auth(rq_file, resolved, &context, &search_paths)?;
        let request = Self::apply_request_defaults(authorized)?;
        let timeout = crate::http::request_timeout(&request)?;
        let confirmation_required = Self::confirmation_required(rq_file, &request, environment);
        Ok(PreparedRequest {
            agent_confirmation_required: confirmation_required || !request.method.is_safe(),
            confirmation_required,
            request,
            timeout,
            auth,
            output: None,
            view: None,
            context,
        })
    }

    fn reject_templated_values(variables: &[Variable]) -> Result<(), RqError> {
        let templated: Vec<&str> = variables
            .iter()
            .filter(|variable| {
                matches!(&variable.value, VariableValue::String(value) if value.contains(['{', '}']))
            })
            .map(|variable| variable.name.as_str())
            .collect();
        if templated.is_empty() {
            return Ok(());
        }
        Err(RqError::Validation(format!(
            "Variable(s) {} contain '{{' or '}}': a runtime value is plain text, so it cannot reference variables or call functions",
            templated.join(", ")
        )))
    }

    fn variables_used(
        rq_file: &RqFile,
        request: &Request,
        prepared: &PreparedRequest,
    ) -> Vec<String> {
        let mut roots = Self::variable_roots(request);
        let declared_auth = prepared
            .auth
            .as_ref()
            .and_then(|auth| rq_file.auth_providers.get(&auth.config.name));
        if let Some(declared) = declared_auth {
            roots.extend(Self::auth_variable_roots(declared));
        }
        variable_dependencies(roots, &prepared.context)
    }

    fn override_changes_request(
        &self,
        target: RequestTarget,
        environment: Option<&str>,
        variables: &[String],
        name: &str,
        prepared: &PreparedRequest,
    ) -> bool {
        let without: Vec<String> = variables
            .iter()
            .filter(|kv| kv.split_once('=').map(|(key, _)| key.trim()) != Some(name))
            .cloned()
            .collect();
        let Ok(other) = self.prepare_request(target, environment, &without) else {
            return true;
        };
        if Self::sends_the_same(&other, prepared) {
            return false;
        }
        self.prepare_request(target, environment, &without)
            .is_ok_and(|again| Self::sends_the_same(&again, &other))
    }

    fn sends_the_same(a: &PreparedRequest, b: &PreparedRequest) -> bool {
        a.request == b.request && Self::auth_of(a) == Self::auth_of(b)
    }

    fn redirects_or_reauthorizes(baseline: &PreparedRequest, prepared: &PreparedRequest) -> bool {
        Self::origin_of(&baseline.request.url) != Self::origin_of(&prepared.request.url)
            || Self::auth_of(baseline) != Self::auth_of(prepared)
    }

    fn auth_of(prepared: &PreparedRequest) -> Option<&AuthConfig> {
        prepared.auth.as_ref().map(|auth| &auth.config)
    }

    fn origin_of(url: &str) -> String {
        let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
        let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        format!(
            "{}://{}",
            scheme.to_ascii_lowercase(),
            authority.to_ascii_lowercase()
        )
    }

    fn variable_roots(request: &Request) -> Vec<String> {
        let texts = [&request.url]
            .into_iter()
            .chain(
                request
                    .headers
                    .iter()
                    .flat_map(|(name, value)| [name, value]),
            )
            .chain(&request.body)
            .chain(&request.timeout)
            .chain(&request.auth);
        let slot_variables =
            request
                .slot_bindings
                .iter()
                .filter_map(|binding| match &binding.value {
                    SlotValue::Variable(name) => Some(name.clone()),
                    _ => None,
                });
        texts
            .flat_map(|text| crate::syntax::resolve::referenced_variable_names(text))
            .chain(request.headers_var.clone())
            .chain(slot_variables)
            .collect()
    }

    fn auth_variable_roots(config: &AuthConfig) -> Vec<String> {
        config
            .fields
            .values()
            .flat_map(|field| referenced_variable_names(&field.value))
            .collect()
    }

    fn confirmation_required(
        rq_file: &RqFile,
        request: &Request,
        environment: Option<&str>,
    ) -> bool {
        request.confirm
            || environment.is_some_and(|name| rq_file.confirm_environments.contains(name))
    }

    fn reject_protection_violations(context: &VariableContext) -> Result<(), RqError> {
        match context.protection_error() {
            Some(message) => Err(RqError::Validation(message)),
            None => Ok(()),
        }
    }

    fn protected_secret_errors(context: &VariableContext) -> Vec<RqError> {
        context
            .protected_secrets()
            .into_iter()
            .map(|(protected, message)| {
                let declaration = &protected.declaration;
                RqError::Syntax(SyntaxError::with_file(
                    message,
                    declaration.line + 1,
                    declaration.character + 1,
                    0..0,
                    declaration.file.clone(),
                ))
            })
            .collect()
    }

    fn require_runtime_variables(request: &Request, cli_vars: &[Variable]) -> Result<(), RqError> {
        let mut seen = HashSet::new();
        let missing: Vec<&str> = request
            .required_names()
            .filter(|name| !cli_vars.iter().any(|v| &v.name == *name))
            .map(String::as_str)
            .filter(|name| seen.insert(*name))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        Err(RqError::Validation(format!(
            "Required variable(s) not set: {}",
            missing.join(", ")
        )))
    }

    fn resolve_request(
        &self,
        mut request: Request,
        context: &VariableContext,
        search_paths: &[PathBuf],
        environment: Option<&str>,
    ) -> Result<Request, RqError> {
        Self::reject_mistyped_slots(&request, context)?;
        if let Some(header_var) = request.headers_var.clone() {
            let headers = std::mem::take(&mut request.headers);
            request.headers =
                Self::apply_headers_var(&header_var, headers, context).map_err(|e| {
                    let (line, col, path) = crate::syntax::resolve::find_variable_location(
                        &*self.fs,
                        search_paths,
                        &header_var,
                    );
                    RqError::Syntax(crate::syntax::error::SyntaxError::with_file(
                        e,
                        line,
                        col,
                        0..0,
                        path.display().to_string(),
                    ))
                })?;
        }
        Self::log_variable_sources(&request, context, environment);
        Ok(crate::syntax::resolve::resolve_variables(
            request,
            context,
            search_paths,
            &*self.fs,
        )?)
    }

    fn apply_auth(
        &self,
        rq_file: &RqFile,
        mut request: Request,
        context: &VariableContext,
        search_paths: &[PathBuf],
    ) -> Result<(Request, Option<PreparedAuth>), RqError> {
        let Some(declared) = Self::auth_config_of(rq_file, &request)? else {
            return Ok((request, None));
        };
        let config = crate::syntax::resolve::resolve_auth_provider(
            declared.clone(),
            context,
            search_paths,
            &*self.fs,
        )?;
        Logger::debug(&format!(
            "* Applying auth '{}' ({})",
            config.name,
            config.auth_type.as_str()
        ));
        let provider = crate::auth::get_provider(&config.auth_type);
        let (headers, applied) =
            provider.known_token(&config, context, std::mem::take(&mut request.headers));
        if !applied || provider.known_token_reads_fields() {
            self.validate_resolved_auth(&config)?;
        }
        request.headers = headers;
        Ok((
            request,
            Some(PreparedAuth {
                config,
                token_required: !applied,
            }),
        ))
    }

    fn validate_resolved_auth(&self, config: &AuthConfig) -> Result<(), RqError> {
        config.validate().map_err(|e| {
            let (line, column) = if e.span.is_empty() {
                (config.line + 1, config.character + 1)
            } else {
                let source = self.fs.read(&config.file_path).unwrap_or_default();
                crate::syntax::reader::line_col_at(&source, e.span.start)
            };
            RqError::Syntax(crate::syntax::error::SyntaxError::with_file(
                format!("{} once its variables are resolved", e.message),
                line,
                column,
                e.span,
                config.file_path.display().to_string(),
            ))
        })
    }

    fn source_targets(&self, request: &Request, source_path: &Path) -> SourceTargets {
        if request.output.is_empty() && request.view.is_none() {
            return SourceTargets::default();
        }
        let root = self.source_root(source_path);
        SourceTargets {
            output: self.output_target(request, &root),
            view: self.view_target(request, &root),
        }
    }

    fn output_target(&self, request: &Request, root: &SourceRoot) -> Option<OutputTarget> {
        OutputTarget::resolve(&request.output, &root.path)
            .map(|target| self.without_links_out_of(target, root))
    }

    fn view_target(&self, request: &Request, root: &SourceRoot) -> Option<ViewTarget> {
        let view = request.view.as_ref()?;
        let path = crate::paths::normalize_lexically(&crate::paths::join_lexically(
            &view.base_dir,
            &view.path,
        ));
        let error = self.view_error(&path, root);
        Some(ViewTarget { path, error })
    }

    fn view_error(&self, path: &str, root: &SourceRoot) -> Option<String> {
        if crate::paths::depth_below(path, &root.path).is_none_or(|depth| depth == 0) {
            return Some(format!(
                "View {path} is outside the source folder {}",
                root.path
            ));
        }
        if let Some(link_error) = self.link_out_of(path, root) {
            return Some(link_error);
        }
        (!self.fs.is_file(Path::new(path))).then(|| format!("View {path} not found"))
    }

    fn source_root(&self, source_path: &Path) -> SourceRoot {
        let folder = if self.fs.is_file(source_path) {
            source_path.parent().unwrap_or(source_path)
        } else {
            source_path
        };
        let path = crate::paths::clean_path(
            &self
                .fs
                .canonicalize(folder)
                .unwrap_or_else(|_| folder.to_path_buf()),
        );
        let real = self
            .fs
            .real_path(Path::new(&path))
            .map(|real| crate::paths::clean_path(&real))
            .unwrap_or_else(|_| path.clone());
        SourceRoot { path, real }
    }

    fn without_links_out_of(&self, target: OutputTarget, root: &SourceRoot) -> OutputTarget {
        if target.error.is_some() {
            return target;
        }
        match self.link_out_of(&target.path, root) {
            Some(error) => OutputTarget {
                error: Some(error),
                ..target
            },
            None => target,
        }
    }

    fn link_out_of(&self, path: &str, root: &SourceRoot) -> Option<String> {
        Path::new(path)
            .ancestors()
            .take_while(|ancestor| {
                crate::paths::depth_below(&ancestor.to_string_lossy(), &root.path)
                    .is_some_and(|d| d > 0)
            })
            .find(|ancestor| self.fs.is_symlink(ancestor) && !self.leads_into(ancestor, &root.real))
            .map(|link| {
                format!(
                    "{} is a symbolic link that leads outside the source folder {}",
                    crate::paths::clean_path(link),
                    root.path
                )
            })
    }

    fn leads_into(&self, link: &Path, real_root: &str) -> bool {
        self.fs
            .real_path(link)
            .ok()
            .filter(|real| real != link)
            .is_some_and(|real| {
                crate::paths::depth_below(&crate::paths::clean_path(&real), real_root).is_some()
            })
    }

    async fn authorize(mut prepared: PreparedRequest) -> Result<PreparedRequest, RqError> {
        let Some(auth) = prepared.auth.as_ref().filter(|auth| auth.token_required) else {
            return Ok(prepared);
        };
        let request = &mut prepared.request;
        let provider = crate::auth::get_provider(&auth.config.auth_type);
        let (url, headers) = provider
            .configure(
                &auth.config,
                &prepared.context,
                request.url.clone(),
                std::mem::take(&mut request.headers),
            )
            .await
            .map_err(|e| {
                RqError::Auth(format!("Configuration '{}' failed: {e}", auth.config.name))
            })?;
        request.url = url;
        request.headers = headers;
        Ok(prepared)
    }

    fn auth_name_of(request: &Request) -> Option<&str> {
        request
            .auth
            .as_deref()
            .filter(|name| !name.trim().is_empty())
    }

    fn auth_config_of<'a>(
        rq_file: &'a RqFile,
        request: &Request,
    ) -> Result<Option<&'a AuthConfig>, RqError> {
        let Some(auth_name) = Self::auth_name_of(request) else {
            return Ok(None);
        };
        rq_file
            .auth_providers
            .get(auth_name)
            .map(Some)
            .ok_or_else(|| {
                RqError::Validation(format!("Auth configuration '{auth_name}' not found"))
            })
    }

    fn request_info(rq_file: &RqFile, request: &Request) -> RequestInfo {
        let endpoint = request
            .endpoint
            .as_ref()
            .and_then(|name| rq_file.endpoints.get(name));
        let endpoint_file =
            endpoint.map(|ep| Self::declaring_file(rq_file, ep.source_path.as_deref()));
        RequestInfo {
            name: request.name.clone(),
            method: request.method.as_str().to_string(),
            url: request.url.clone(),
            description: request.description.clone(),
            endpoint: request.endpoint.clone(),
            endpoint_description: endpoint.and_then(|ep| ep.description.clone()),
            file: crate::paths::clean_path(&rq_file.path),
            request_file: Self::declaring_file(rq_file, request.source_path.as_deref()),
            line: request.line,
            character: request.character,
            endpoint_file,
            endpoint_line: endpoint.map(|ep| ep.line),
            endpoint_character: endpoint.map(|ep| ep.character),
        }
    }

    fn declaring_file(rq_file: &RqFile, source_path: Option<&str>) -> String {
        source_path
            .map(crate::paths::clean_path_str)
            .map(str::to_string)
            .unwrap_or_else(|| crate::paths::clean_path(&rq_file.path))
    }

    fn request_details(
        request: Request,
        auth_name: Option<String>,
        auth_type: Option<String>,
        rq_file: &RqFile,
        confirmation_required: bool,
        targets: SourceTargets,
    ) -> RequestDetails {
        let request_file = Self::declaring_file(rq_file, request.source_path.as_deref());
        RequestDetails {
            name: request.name,
            auth_name,
            auth_type,
            url: request.url,
            headers: request.headers,
            method: request.method.as_str().to_string(),
            body: request.body,
            timeout: request.timeout,
            description: request.description,
            required_variables: request
                .required_variables
                .into_iter()
                .map(|required| required.name)
                .collect(),
            confirmation_required,
            output: targets.output,
            view: targets.view,
            file: crate::paths::clean_path(&rq_file.path),
            request_file,
            line: request.line,
            character: request.character,
        }
    }

    fn require_environment(rq_file: &RqFile, environment: Option<&str>) -> Result<(), RqError> {
        let Some(env_name) = environment else {
            return Ok(());
        };
        let vars = rq_file
            .environments
            .get(env_name)
            .ok_or_else(|| RqError::EnvironmentNotFound(env_name.to_string()))?;
        Self::log_environment(env_name, &rq_file.path, vars);
        Ok(())
    }

    fn file_context(
        &self,
        rq_file: &RqFile,
        source_path: &Path,
        environment: Option<&str>,
    ) -> VariableContextBuilder {
        let secrets = self.collect_secrets_for_env(source_path, environment);
        VariableContext::for_file(rq_file, environment, secrets)
    }

    fn request_context(
        file_context: &VariableContextBuilder,
        endpoint_variables: Vec<Variable>,
        request_variables: Vec<Variable>,
        cli_variables: Vec<Variable>,
    ) -> VariableContext {
        file_context
            .clone()
            .endpoint_variables(endpoint_variables)
            .request_variables(request_variables)
            .cli_variables(cli_variables)
            .build()
    }

    fn empty_variables<'a>(names: impl IntoIterator<Item = &'a String>) -> Vec<Variable> {
        names
            .into_iter()
            .map(|name| Variable {
                name: name.clone(),
                value: VariableValue::String(String::new()),
            })
            .collect()
    }

    fn collect_secrets_for_env(&self, source_path: &Path, env: Option<&str>) -> Vec<Variable> {
        self.secrets.collect(&self.context_dir(source_path), env)
    }

    fn context_dir(&self, source_path: &Path) -> PathBuf {
        if self.fs.is_dir(source_path) {
            return source_path.to_path_buf();
        }
        match source_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }

    fn env_file_path(&self, source_path: &Path) -> PathBuf {
        self.context_dir(source_path).join(".env")
    }

    fn collect_paths(&self, source_path: &Path) -> Result<Vec<PathBuf>, RqError> {
        if !self.fs.exists(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }
        let mut paths = Vec::new();
        if self.fs.is_file(source_path) {
            paths.push(source_path.to_path_buf());
        } else if self.fs.is_dir(source_path) {
            paths = self.discover_rq_files(source_path)?;
        } else {
            return Err(RqError::NotADirectory(source_path.display().to_string()));
        }
        paths.sort();
        Ok(paths)
    }

    fn load_rq_file_with_request(
        &self,
        source_path: &Path,
        request_name: &str,
    ) -> Result<(RqFile, Vec<RqError>), RqError> {
        if self.fs.is_file(source_path) {
            return Ok((self.load_rq_file(source_path)?, Vec::new()));
        }

        if !self.fs.is_dir(source_path) {
            return Err(RqError::DirectoryNotFound(
                source_path.display().to_string(),
            ));
        }

        let mut rq_files = Vec::new();
        let parse_errors = self.collect_rq_files_parsed(source_path, &mut rq_files)?;
        let found = rq_files.into_iter().find(|rq_file| {
            rq_file
                .requests
                .iter()
                .any(|r| r.request.name == request_name)
        });
        if let Some(rq_file) = found {
            return Ok((rq_file, parse_errors));
        }
        match parse_errors.into_iter().next() {
            Some(parse_error) => Err(parse_error),
            None => Err(RqError::RequestNotFound(format!(
                "Request '{}' not found in directory: {}",
                request_name,
                source_path.display()
            ))),
        }
    }

    fn collect_rq_paths(&self, dir: &Path, paths: &mut Vec<PathBuf>) -> Result<(), RqError> {
        paths.extend(crate::paths::walk_rq_files(&*self.fs, dir)?);
        Ok(())
    }

    fn check_variables(
        &self,
        rq_file: &RqFile,
        source_path: &Path,
        env_name: Option<&str>,
    ) -> Vec<RqError> {
        let file_context = self.file_context(rq_file, source_path, env_name);
        let base_context = file_context.clone().build();
        let mut errors = Self::protected_secret_errors(&base_context);
        let secret_vars = &base_context.secret_variables;

        let mut checked_names: std::collections::HashSet<String> = std::collections::HashSet::new();

        let all_declared: Vec<_> = base_context
            .file_variables
            .iter()
            .chain(base_context.environment_variables.iter())
            .cloned()
            .collect();
        for v in &all_declared {
            checked_names.insert(v.name.clone());
        }
        let declared_search_paths: Vec<std::path::PathBuf> = std::iter::once(rq_file.path.clone())
            .chain(rq_file.imported_files.iter().cloned())
            .collect();
        let mut broken_var_names: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for e in crate::syntax::resolve::collect_declared_variable_errors(
            &all_declared,
            secret_vars,
            &declared_search_paths,
            &*self.fs,
        ) {
            if let Some(var_name) = extract_unresolved_var_name(&e.message) {
                broken_var_names.insert(var_name);
            }
            errors.push(RqError::Syntax(e));
        }

        let mut endpoint_reported: std::collections::HashSet<(Option<String>, String)> =
            std::collections::HashSet::new();

        for req_with_vars in &rq_file.requests {
            let scoped_vars: Vec<_> = req_with_vars
                .endpoint_variables
                .iter()
                .chain(req_with_vars.request_variables.iter())
                .filter(|v| checked_names.insert(v.name.clone()))
                .cloned()
                .collect();
            let scoped_context: Vec<_> = all_declared
                .iter()
                .chain(secret_vars.iter())
                .cloned()
                .collect();
            for e in crate::syntax::resolve::collect_declared_variable_errors(
                &scoped_vars,
                &scoped_context,
                std::slice::from_ref(&rq_file.path),
                &*self.fs,
            ) {
                if extract_unresolved_var_name(&e.message)
                    .map(|n| broken_var_names.contains(&n))
                    .unwrap_or(false)
                {
                    continue;
                }
                errors.push(RqError::Syntax(e));
            }
            let required_placeholders =
                Self::empty_variables(req_with_vars.request.required_names());
            let context = Self::request_context(
                &file_context,
                req_with_vars.endpoint_variables.clone(),
                req_with_vars.request_variables.clone(),
                required_placeholders,
            );

            let search_paths = Self::build_search_paths(
                &req_with_vars.request,
                &rq_file.path,
                &rq_file.imported_files,
                &self.env_file_path(source_path),
            );

            let owning_endpoint = req_with_vars
                .request
                .endpoint
                .as_ref()
                .and_then(|name| rq_file.endpoints.get(name));

            for e in crate::syntax::resolve::collect_variable_errors(
                &req_with_vars.request,
                owning_endpoint,
                &context,
                &search_paths,
                &*self.fs,
            ) {
                if extract_unresolved_var_name(&e.message)
                    .map(|n| broken_var_names.contains(&n))
                    .unwrap_or(false)
                {
                    continue;
                }
                let ep_key = (req_with_vars.request.endpoint.clone(), e.message.clone());
                if req_with_vars.request.endpoint.is_some() && !endpoint_reported.insert(ep_key) {
                    continue;
                }
                errors.push(RqError::Syntax(e));
            }
        }

        for ep_def in rq_file.endpoints.values() {
            let ep_context = file_context
                .clone()
                .endpoint_variables(ep_def.variables.clone())
                .build();
            let ep_type_errors = crate::syntax::resolve::collect_slot_type_errors(
                &ep_def.slot_bindings,
                ep_def.source_path.as_deref(),
                &ep_context,
            );
            let ep_mistyped = crate::syntax::resolve::mistyped_variable_names(
                &ep_def.slot_bindings,
                &ep_type_errors,
            );
            for e in ep_type_errors {
                errors.push(RqError::Syntax(e));
            }

            if !ep_def.has_requests {
                let ep_line_1 = ep_def.line + 1;
                let ep_col_1 = ep_def.character + 1;
                let source_path_arr = std::slice::from_ref(&rq_file.path);
                let mut error_index = 0usize;
                let mut check_ep = |s: &str| -> Option<RqError> {
                    if let Err(mut e) = crate::syntax::resolve::check_string(
                        s,
                        &base_context,
                        source_path_arr,
                        &*self.fs,
                    ) {
                        if ep_mistyped
                            .iter()
                            .any(|name| e.message.contains(name.as_str()))
                        {
                            return None;
                        }
                        if e.line == 0 || e.line != ep_line_1 {
                            e.line = ep_line_1;
                            e.column = ep_col_1 + error_index;
                            if let Some(ref path) = ep_def.source_path {
                                e.file_path = Some(path.clone());
                            }
                        }
                        error_index += 1;
                        Some(RqError::Syntax(e))
                    } else {
                        None
                    }
                };
                let push_ep_error = |errors: &mut Vec<RqError>, e: RqError| {
                    if let RqError::Syntax(ref se) = e {
                        if extract_unresolved_var_name(&se.message)
                            .map(|n| broken_var_names.contains(&n))
                            .unwrap_or(false)
                        {
                            return;
                        }
                    }
                    errors.push(e);
                };
                if !ep_def.url.is_empty() {
                    if let Some(e) = check_ep(&ep_def.url) {
                        push_ep_error(&mut errors, e);
                    }
                }
                if let Some(ref var_name) = ep_def.headers_var {
                    let is_defined_headers = matches!(
                        base_context.as_map().get(var_name.as_str()),
                        Some(VariableValue::Headers(_))
                    );
                    if !is_defined_headers {
                        if let Some(e) = check_ep(&format!("{{{{{var_name}}}}}")) {
                            push_ep_error(&mut errors, e);
                        }
                    }
                }
                if let Some(ref qs) = ep_def.qs {
                    if let Some(e) = check_ep(qs) {
                        push_ep_error(&mut errors, e);
                    }
                }
            }
        }

        let mut seen = std::collections::HashSet::new();
        errors.retain(|e| {
            if let RqError::Syntax(se) = e {
                seen.insert((se.file_path.clone(), se.line, se.message.clone()))
            } else {
                true
            }
        });
        errors
    }

    fn check_auth_references(&self, rq_file: &RqFile) -> Vec<RqError> {
        let file = rq_file.path.to_string_lossy().to_string();
        let endpoint_references = rq_file
            .endpoints
            .values()
            .filter_map(|endpoint| Self::auth_reference(&endpoint.auth, &endpoint.auth_location));
        let request_references = rq_file
            .requests
            .iter()
            .filter_map(|req| Self::auth_reference(&req.request.auth, &req.request.auth_location));

        let mut references: Vec<(&str, &AuthLocation)> = endpoint_references
            .chain(request_references)
            .filter(|(auth_name, location)| {
                location.file == file && !rq_file.auth_providers.contains_key(*auth_name)
            })
            .collect();
        references.sort_by_key(|(_, location)| (location.line, location.character));

        let mut reported = std::collections::HashSet::new();
        references
            .into_iter()
            .filter(|(auth_name, location)| {
                reported.insert((location.line, location.character, *auth_name))
            })
            .map(|(auth_name, location)| {
                RqError::Syntax(crate::syntax::error::SyntaxError::with_file(
                    format!("Auth configuration '{auth_name}' not found"),
                    location.line + 1,
                    location.character + 1,
                    0..0,
                    crate::paths::clean_path(&rq_file.path),
                ))
            })
            .collect()
    }

    fn check_views(&self, rq_file: &RqFile, source_path: &Path) -> Vec<RqError> {
        let file = rq_file.path.to_string_lossy().to_string();
        let mut root = None;
        rq_file
            .requests
            .iter()
            .map(|req| &req.request)
            .filter(|request| request.source_path.as_deref() == Some(file.as_str()))
            .filter_map(|request| {
                let view = request.view.as_ref()?;
                let root = root.get_or_insert_with(|| self.source_root(source_path));
                let error = self.view_target(request, root)?.error?;
                Some(RqError::Syntax(
                    crate::syntax::error::SyntaxError::with_file(
                        error,
                        view.line + 1,
                        view.character + 1,
                        0..0,
                        crate::paths::clean_path(&rq_file.path),
                    ),
                ))
            })
            .collect()
    }

    fn auth_reference<'a>(
        auth: &'a Option<String>,
        location: &'a Option<AuthLocation>,
    ) -> Option<(&'a str, &'a AuthLocation)> {
        let auth_name = auth.as_deref()?;
        if auth_name.trim().is_empty() || auth_name.contains("{{") {
            return None;
        }
        Some((auth_name, location.as_ref()?))
    }

    fn collect_rq_files_parsed(
        &self,
        dir: &Path,
        rq_files: &mut Vec<RqFile>,
    ) -> Result<Vec<RqError>, RqError> {
        Ok(self.collect_rq_files_reporting_all(dir, rq_files)?.0)
    }

    fn collect_rq_files_reporting_all(
        &self,
        dir: &Path,
        rq_files: &mut Vec<RqFile>,
    ) -> Result<(Vec<RqError>, usize), RqError> {
        let paths = self.discover_rq_files(dir)?;
        let mut parse_errors = Vec::new();
        let mut failed_files = 0;
        for path in paths {
            match self.load_rq_file_reporting_all(&path) {
                Ok(rq_file) => rq_files.push(rq_file),
                Err(errors) => {
                    failed_files += 1;
                    parse_errors.extend(errors);
                }
            }
        }
        Ok((Self::dedup_syntax_errors(parse_errors), failed_files))
    }

    fn dedup_syntax_errors(errors: Vec<RqError>) -> Vec<RqError> {
        let mut seen = HashSet::new();
        errors
            .into_iter()
            .filter(|error| match error {
                RqError::Syntax(e) => {
                    seen.insert((e.file_path.clone(), e.line, e.column, e.message.clone()))
                }
                _ => true,
            })
            .collect()
    }

    fn build_search_paths(
        request: &crate::syntax::parse_result::Request,
        file_path: &Path,
        imported_files: &[PathBuf],
        env_file: &Path,
    ) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Some(src) = &request.source_path {
            paths.push(PathBuf::from(src));
        }
        paths.push(file_path.to_path_buf());
        paths.extend_from_slice(imported_files);
        for rf in &request.related_files {
            paths.push(PathBuf::from(rf));
        }
        paths.push(env_file.to_path_buf());
        paths
    }

    fn apply_headers_var(
        header_var: &str,
        existing_headers: Vec<(String, String)>,
        ctx: &crate::syntax::variable_context::VariableContext,
    ) -> Result<Vec<(String, String)>, String> {
        let mut merged = Self::expand_headers_var(header_var, ctx)?;
        for (ck, cv) in existing_headers {
            if let Some(i) = merged
                .iter()
                .position(|(ek, _)| ek.eq_ignore_ascii_case(&ck))
            {
                merged[i] = (ck, cv);
            } else {
                merged.push((ck, cv));
            }
        }
        Ok(merged)
    }

    fn expand_headers_var(
        name: &str,
        ctx: &crate::syntax::variable_context::VariableContext,
    ) -> Result<Vec<(String, String)>, String> {
        Self::expand_headers_var_inner(name, ctx, 0)
    }

    fn expand_headers_var_inner(
        name: &str,
        ctx: &crate::syntax::variable_context::VariableContext,
        depth: usize,
    ) -> Result<Vec<(String, String)>, String> {
        if depth > 20 {
            return Err(format!(
                "Recursion limit exceeded resolving headers variable '{name}': check for circular references"
            ));
        }
        let mut all: Vec<&crate::syntax::variable_context::Variable> = Vec::new();
        all.extend(&ctx.file_variables);
        all.extend(&ctx.environment_variables);
        all.extend(&ctx.secret_variables);
        all.extend(&ctx.endpoint_variables);
        all.extend(&ctx.request_variables);
        all.extend(&ctx.cli_variables);
        if let Some(var) = all.into_iter().rev().find(|v| v.name == name) {
            match &var.value {
                VariableValue::Json(_) | VariableValue::String(_) => {
                    return Err(format!("Variable '{name}' is not a headers map"));
                }
                VariableValue::Headers(h) => {
                    return Ok(h.clone());
                }
                VariableValue::Reference(ref_name) => {
                    let resolved_name = ref_name.clone();
                    return Self::expand_headers_var_inner(&resolved_name, ctx, depth + 1);
                }
                VariableValue::SystemFunction { .. } => {
                    return Err(format!(
                        "Variable '{name}' is a function call and cannot be used as headers"
                    ));
                }
            }
        }
        Err(format!("Unresolved variable: '{name}'"))
    }

    fn parse_cli_variables(variables: &[String]) -> Result<Vec<Variable>, RqError> {
        variables
            .iter()
            .map(|kv| Self::parse_cli_variable(kv))
            .collect()
    }

    fn parse_cli_variable(kv: &str) -> Result<Variable, RqError> {
        let (name, value) = kv.split_once('=').ok_or_else(|| {
            RqError::Validation(format!("Invalid variable '{kv}': expected NAME=VALUE"))
        })?;
        let name = name.trim();
        if name.is_empty() {
            return Err(RqError::Validation(format!(
                "Invalid variable '{kv}': name is empty"
            )));
        }
        Ok(Variable {
            name: name.to_string(),
            value: VariableValue::String(value.to_string()),
        })
    }

    fn collect_import_closure(&self, source_path: &Path) -> Vec<PathBuf> {
        let mut processed: HashSet<PathBuf> = HashSet::new();
        let mut to_process = vec![source_path.to_path_buf()];
        let mut file_paths = Vec::new();
        while let Some(path) = to_process.pop() {
            if processed.contains(&path) {
                continue;
            }
            processed.insert(path.clone());
            let imports = self
                .load_rq_file_lenient(&path)
                .map(|f| f.imported_files)
                .unwrap_or_default();
            for import in imports {
                if !processed.contains(&import) {
                    to_process.push(import);
                }
            }
            file_paths.push(path);
        }
        file_paths
    }

    fn resolution_paths(
        &self,
        source_path: &Path,
        scope_file: Option<&Path>,
    ) -> Result<Vec<PathBuf>, RqError> {
        match scope_file {
            Some(file) if self.fs.is_file(file) => Ok(self.import_closure_sorted(file)),
            _ if self.fs.is_file(source_path) => Ok(self.import_closure_sorted(source_path)),
            _ => self.collect_paths(source_path),
        }
    }

    fn request_scopes(&self, paths: &[PathBuf]) -> Vec<RequestScope> {
        paths
            .iter()
            .filter_map(|path| self.load_rq_file_lenient(path))
            .flat_map(|rq_file| rq_file.request_scopes)
            .collect()
    }

    fn reference_locations(refs: Vec<(usize, usize, PathBuf)>) -> Vec<ReferenceLocation> {
        refs.into_iter()
            .map(|(line, character, path)| ReferenceLocation {
                file: crate::paths::clean_path(&path),
                line,
                character,
                shared: false,
            })
            .collect()
    }

    fn reference_paths(
        &self,
        source_path: &Path,
        scope_file: Option<&Path>,
        definition_file: impl Fn(&[PathBuf]) -> Option<PathBuf>,
    ) -> Result<Vec<PathBuf>, RqError> {
        let candidates = self.collect_paths(source_path)?;
        let Some(file) = scope_file.filter(|f| self.fs.is_file(f)) else {
            return Ok(candidates);
        };

        let closure = self.import_closure_sorted(file);
        let Some(anchor) = definition_file(&closure).or_else(|| self.canonical(file)) else {
            return Ok(closure);
        };

        let mut paths: Vec<PathBuf> = candidates
            .into_iter()
            .filter(|candidate| {
                self.canonical(candidate) == Some(anchor.clone())
                    || self
                        .import_closure_sorted(candidate)
                        .iter()
                        .any(|imported| self.canonical(imported) == Some(anchor.clone()))
            })
            .collect();

        if paths.is_empty() {
            return Ok(closure);
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    fn variable_definition_file(&self, paths: &[PathBuf], name: &str) -> Option<PathBuf> {
        for path in paths {
            let Some(rq_file) = self.load_rq_file_lenient(path) else {
                continue;
            };
            let file = rq_file
                .let_variable_locations
                .get(name)
                .map(|(file, _, _)| file.as_str())
                .or_else(|| {
                    Self::required_variables_of(&rq_file)
                        .find(|(_, required)| required.name == name)
                        .map(|(file, _)| file)
                })
                .or_else(|| {
                    rq_file
                        .env_variable_locations
                        .values()
                        .find_map(|key_map| key_map.get(name))
                        .map(|(file, _, _)| file.as_str())
                });
            if let Some(file) = file {
                return Some(PathBuf::from(file));
            }
        }
        None
    }

    fn endpoint_definition_file(&self, paths: &[PathBuf], name: &str) -> Option<PathBuf> {
        for path in paths {
            let Some(rq_file) = self.load_rq_file_lenient(path) else {
                continue;
            };
            if let Some(endpoint) = rq_file.endpoints.get(name) {
                return Some(
                    endpoint
                        .source_path
                        .as_deref()
                        .map(PathBuf::from)
                        .unwrap_or_else(|| rq_file.path.clone()),
                );
            }
        }
        None
    }

    fn import_closure_sorted(&self, file: &Path) -> Vec<PathBuf> {
        let mut paths = self.collect_import_closure(file);
        paths.sort();
        paths.dedup();
        paths
    }

    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        self.fs.canonicalize(path).ok()
    }

    fn collect_auth_entries(
        &self,
        dir: &Path,
        auth_map: &mut HashMap<String, (String, String, usize, usize)>,
    ) -> Result<Vec<RqError>, RqError> {
        let mut paths = Vec::new();
        self.collect_rq_paths(dir, &mut paths)?;
        Ok(self.collect_auth_entries_from_paths(&paths, auth_map))
    }

    fn collect_auth_entries_from_paths(
        &self,
        paths: &[PathBuf],
        auth_map: &mut HashMap<String, (String, String, usize, usize)>,
    ) -> Vec<RqError> {
        let mut parse_errors = Vec::new();
        for path in paths {
            let rq_file = match self.load_rq_file(path) {
                Ok(rq_file) => Some(rq_file),
                Err(error) => {
                    parse_errors.push(error);
                    self.load_rq_file_lenient(path)
                }
            };
            if let Some(rq_file) = rq_file {
                for (auth_name, provider) in rq_file.auth_providers.iter() {
                    auth_map.insert(
                        auth_name.clone(),
                        (
                            provider.auth_type.as_str().to_string(),
                            provider.file_path.to_string_lossy().to_string(),
                            provider.line,
                            provider.character,
                        ),
                    );
                }
            }
        }
        parse_errors
    }

    fn find_auth_provider(
        &self,
        dir: &Path,
        name: &str,
    ) -> Result<Option<(crate::syntax::auth::Config, PathBuf)>, RqError> {
        let mut paths = Vec::new();
        self.collect_rq_paths(dir, &mut paths)?;
        for path in paths {
            if let Ok(rq_file) = self.load_rq_file(&path) {
                if let Some(config) = rq_file.auth_providers.get(name) {
                    return Ok(Some((config.clone(), path)));
                }
            }
        }
        Ok(None)
    }

    fn collect_environment_names(
        &self,
        dir: &Path,
        env_names: &mut HashSet<String>,
    ) -> Result<(), RqError> {
        let mut paths = Vec::new();
        self.collect_rq_paths(dir, &mut paths)?;
        for path in paths {
            if let Ok(rq_file) = self.load_rq_file(&path) {
                for env_name in rq_file.environments.keys() {
                    env_names.insert(env_name.clone());
                }
            }
        }
        Ok(())
    }
}

#[cfg(feature = "native")]
impl Default for RqClient {
    fn default() -> Self {
        Self::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            Arc::new(native::ReqwestHttpClient),
        )
    }
}

fn extract_unresolved_var_name(message: &str) -> Option<String> {
    for prefix in &["Unresolved variable: '", "Variable '"] {
        if let Some(start) = message.find(prefix).map(|i| i + prefix.len()) {
            if let Some(end) = message[start..].find('\'') {
                return Some(message[start..start + end].to_string());
            }
        }
    }
    None
}

#[cfg(all(test, feature = "native"))]
mod check_source_tests {
    use super::RqClient;

    #[test]
    fn check_path_names_the_file_it_cannot_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("invalid_utf8.rq");
        std::fs::write(&file, b"rq get(\"http://localhost/\xff\");\n").expect("write");
        let target = RqClient::default()
            .check_path(&file, None)
            .expect("check_path failed");
        assert!(target[0].to_string().contains("invalid_utf8.rq"));
    }

    #[test]
    fn check_source_accepts_clean_request() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = RqClient::default()
            .check_source(
                "rq basic(\"http://localhost:8080/get\");\n",
                &dir.path().join("draft.rq"),
                None,
            )
            .expect("check_source failed");
        assert!(target.is_empty());
    }

    #[test]
    fn check_source_reports_syntax_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = RqClient::default()
            .check_source(
                "rq basic(\"http://localhost:8080/get\"\n",
                &dir.path().join("draft.rq"),
                None,
            )
            .expect("check_source failed");
        assert_eq!(target.len(), 1);
    }

    #[test]
    fn check_source_resolves_import_relative_to_draft_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("shared.rq"),
            "env local {\n    base_url: \"http://localhost:8080\",\n}\n",
        )
        .expect("write shared");
        let target = RqClient::default()
            .check_source(
                "import \"shared\";\n\nrq list(\"{{base_url}}/users\");\n",
                &dir.path().join("draft.rq"),
                Some("local"),
            )
            .expect("check_source failed");
        assert!(target.is_empty(), "expected no errors, got {target:?}");
    }

    #[test]
    fn check_source_reports_unresolvable_import() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = RqClient::default()
            .check_source(
                "import \"missing\";\n\nrq list(\"http://localhost:8080/users\");\n",
                &dir.path().join("draft.rq"),
                None,
            )
            .expect("check_source failed");
        assert_eq!(target.len(), 1);
        assert!(target[0].to_string().contains("missing"));
    }

    #[test]
    fn check_source_reports_unknown_auth_reference() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = RqClient::default()
            .check_source(
                "[auth(\"ghost\")]\nrq basic(\"http://localhost:8080/get\");\n",
                &dir.path().join("draft.rq"),
                None,
            )
            .expect("check_source failed");
        assert_eq!(target.len(), 1);
        assert!(target[0]
            .to_string()
            .contains("Auth configuration 'ghost' not found"));
    }

    #[test]
    fn check_source_accepts_auth_reference_declared_in_draft() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = RqClient::default()
            .check_source(
                "auth token(auth_type.bearer) {\n    token: \"secret\",\n}\n\n[auth(\"token\")]\nrq basic(\"http://localhost:8080/get\");\n",
                &dir.path().join("draft.rq"),
                None,
            )
            .expect("check_source failed");
        assert!(target.is_empty(), "expected no errors, got {target:?}");
    }

    #[test]
    fn check_source_does_not_write_draft_to_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let draft = dir.path().join("draft.rq");
        RqClient::default()
            .check_source("rq basic(\"http://localhost:8080/get\");\n", &draft, None)
            .expect("check_source failed");
        assert!(!draft.exists());
    }
}

#[cfg(all(test, feature = "native"))]
mod scope_file_tests {
    use super::RqClient;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    fn workspace() -> TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("image")).expect("image dir");
        std::fs::create_dir_all(root.join("inma")).expect("inma dir");

        std::fs::write(
            root.join("_shared.rq"),
            "let base_url = \"https://api.example.com\";\n",
        )
        .expect("_shared.rq");

        std::fs::write(
            root.join("image/static.rq"),
            "import \"../_shared\";\n\nlet collection_id = \"static_collection\";\nlet only_static = \"static_only\";\n\nep inma_base(base_url);\n\nrq static(\"{{base_url}}/image/{{collection_id}}/{{only_static}}\");\n",
        )
        .expect("image/static.rq");

        std::fs::write(
            root.join("inma/_shared.rq"),
            "import \"../_shared\";\n\nlet collection_id = \"inma_collection\";\n\nep inma_base(base_url);\n",
        )
        .expect("inma/_shared.rq");

        std::fs::write(
            root.join("inma/collections.rq"),
            "import \"_shared\";\n\nep collections<inma_base>(\"/collections\") {\n    rq get(\"/{{collection_id}}\");\n}\n",
        )
        .expect("inma/collections.rq");

        dir
    }

    fn ends_with(actual: &str, expected: &str) -> bool {
        Path::new(actual).ends_with(PathBuf::from(expected))
    }

    #[test]
    fn scoped_variable_resolves_through_the_import_chain() {
        let dir = workspace();
        let scope = dir.path().join("inma/collections.rq");

        let target = RqClient::default()
            .get_variable(dir.path(), "collection_id", None, false, Some(&scope))
            .expect("get_variable failed");

        assert!(
            ends_with(&target.file, "inma/_shared.rq"),
            "expected inma/_shared.rq, got {}",
            target.file
        );
    }

    #[test]
    fn scoped_variable_follows_the_scope_file() {
        let dir = workspace();
        let scope = dir.path().join("image/static.rq");

        let target = RqClient::default()
            .get_variable(dir.path(), "collection_id", None, false, Some(&scope))
            .expect("get_variable failed");

        assert!(
            ends_with(&target.file, "image/static.rq"),
            "expected image/static.rq, got {}",
            target.file
        );
    }

    #[test]
    fn scoped_variable_lookup_rejects_an_unreachable_definition() {
        let dir = workspace();
        let scope = dir.path().join("inma/collections.rq");

        let target =
            RqClient::default().get_variable(dir.path(), "only_static", None, false, Some(&scope));

        assert!(target.is_err());
    }

    #[test]
    fn unscoped_variable_lookup_spans_the_whole_directory() {
        let dir = workspace();

        let target = RqClient::default()
            .get_variable(dir.path(), "only_static", None, false, None)
            .expect("get_variable failed");

        assert!(
            ends_with(&target.file, "image/static.rq"),
            "expected image/static.rq, got {}",
            target.file
        );
    }

    #[test]
    fn scoped_variable_references_exclude_unreachable_files() {
        let dir = workspace();
        let scope = dir.path().join("inma/collections.rq");

        let target = RqClient::default()
            .list_variable_references(dir.path(), "collection_id", Some(&scope), None)
            .expect("list_variable_references failed");

        assert!(
            !target.iter().any(|r| ends_with(&r.file, "image/static.rq")),
            "image/static.rq must not be in scope, got {target:?}"
        );
        assert!(target
            .iter()
            .any(|r| ends_with(&r.file, "inma/collections.rq")));
    }

    #[test]
    fn unscoped_variable_references_span_the_whole_directory() {
        let dir = workspace();

        let target = RqClient::default()
            .list_variable_references(dir.path(), "collection_id", None, None)
            .expect("list_variable_references failed");

        assert!(target.iter().any(|r| ends_with(&r.file, "image/static.rq")));
    }

    #[test]
    fn scoped_endpoint_resolves_through_the_import_chain() {
        let dir = workspace();
        let scope = dir.path().join("inma/collections.rq");

        let target = RqClient::default()
            .get_endpoint(dir.path(), "inma_base", Some(&scope))
            .expect("get_endpoint failed");

        assert!(
            ends_with(&target.file, "inma/_shared.rq"),
            "expected inma/_shared.rq, got {}",
            target.file
        );
    }

    #[test]
    fn scoped_endpoint_references_exclude_unreachable_files() {
        let dir = workspace();
        let scope = dir.path().join("inma/collections.rq");

        let target = RqClient::default()
            .list_endpoint_references(dir.path(), "inma_base", Some(&scope))
            .expect("list_endpoint_references failed");

        assert!(
            !target.iter().any(|r| ends_with(&r.file, "image/static.rq")),
            "image/static.rq must not be in scope, got {target:?}"
        );
        assert!(target.iter().any(|r| ends_with(&r.file, "inma/_shared.rq")));
    }
}

#[cfg(test)]
mod prepare_request_tests {
    use super::RqClient;
    use crate::syntax::http_method::HttpMethod;
    use crate::syntax::parse_result::Request;
    use crate::syntax::types::ValueType;

    fn request_with_body(body: &str, body_type: Option<ValueType>) -> Request {
        Request {
            name: "post".to_string(),
            url: "http://localhost:8080".to_string(),
            raw_url: "http://localhost:8080".to_string(),
            method: HttpMethod::POST,
            headers: Vec::new(),
            body: Some(body.to_string()),
            body_type,
            headers_var: None,
            slot_bindings: Vec::new(),
            endpoint: None,
            auth: None,
            auth_location: None,
            timeout: None,
            description: None,
            confirm: false,
            output: Vec::new(),
            view: None,
            required_variables: Vec::new(),
            source_path: None,
            related_files: Vec::new(),
            line: 0,
            character: 0,
            declaration_line: 0,
        }
    }

    fn content_type_of(request: Request) -> Option<String> {
        RqClient::apply_request_defaults(request)
            .expect("prepare_request failed")
            .headers
            .into_iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("content-type"))
            .map(|(_, value)| value)
    }

    #[test]
    fn a_json_typed_body_gets_the_json_content_type() {
        let target = content_type_of(request_with_body(
            "{\"name\": \"alice\"}",
            Some(ValueType::Json),
        ));
        assert_eq!(target, Some("application/json".to_string()));
    }

    #[test]
    fn a_string_body_that_looks_like_json_gets_no_content_type() {
        let target = content_type_of(request_with_body(
            "{\"name\": \"alice\"}",
            Some(ValueType::String),
        ));
        assert_eq!(target, None);
    }

    #[test]
    fn an_untyped_body_gets_no_content_type() {
        let target = content_type_of(request_with_body("{\"name\": \"alice\"}", None));
        assert_eq!(target, None);
    }

    #[test]
    fn a_declared_content_type_is_not_overridden() {
        let mut request = request_with_body("{\"a\": 1}", Some(ValueType::Json));
        request.headers.push((
            "Content-Type".to_string(),
            "application/merge-patch+json".to_string(),
        ));
        let target = content_type_of(request);
        assert_eq!(target, Some("application/merge-patch+json".to_string()));
    }
}

#[cfg(test)]
mod parse_cli_variables_tests {
    use super::RqClient;
    use crate::error::RqError;

    fn parse(kv: &str) -> Result<Vec<crate::syntax::Variable>, RqError> {
        RqClient::parse_cli_variables(&[kv.to_string()])
    }

    #[test]
    fn a_name_value_pair_becomes_a_variable() {
        let target = parse("token=abc=123").expect("parse failed");
        assert_eq!(target[0].name, "token");
    }

    #[test]
    fn a_variable_without_equals_is_rejected() {
        let target = parse("token");
        assert!(matches!(target, Err(RqError::Validation(_))));
    }

    #[test]
    fn a_variable_with_an_empty_name_is_rejected() {
        let target = parse(" =abc");
        assert!(matches!(target, Err(RqError::Validation(_))));
    }
}

#[cfg(all(test, feature = "native"))]
mod navigation_tests {
    use super::RqClient;

    fn endpoint_names(source: &std::path::Path) -> Vec<String> {
        RqClient::default()
            .list_endpoints(source)
            .expect("list_endpoints failed")
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    #[test]
    fn endpoint_with_a_body_is_not_a_template() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("api.rq"),
            "ep api(url: \"http://localhost\") {\n    rq get(\"/\");\n}\n",
        )
        .expect("api.rq");
        let target = RqClient::default()
            .list_endpoints(dir.path())
            .expect("list_endpoints failed");
        assert!(!target[0].is_template);
    }

    #[test]
    fn endpoints_of_a_file_include_its_imports() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("base.rq"),
            "ep base(url: \"http://localhost\");\n",
        )
        .expect("base.rq");
        std::fs::write(dir.path().join("main.rq"), "import \"base\";\n").expect("main.rq");
        let target = endpoint_names(&dir.path().join("main.rq"));
        assert_eq!(target, vec!["base".to_string()]);
    }

    #[test]
    fn endpoints_of_a_file_exclude_files_it_does_not_import() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("imported.rq"),
            "ep imported_ep(url: \"http://localhost\");\n",
        )
        .expect("imported.rq");
        std::fs::write(
            dir.path().join("unrelated.rq"),
            "ep unrelated_ep(url: \"http://other.localhost\");\n",
        )
        .expect("unrelated.rq");
        std::fs::write(dir.path().join("main.rq"), "import \"imported\";\n").expect("main.rq");
        let target = endpoint_names(&dir.path().join("main.rq"));
        assert_eq!(target, vec!["imported_ep".to_string()]);
    }

    #[test]
    fn variable_reference_points_at_the_variable_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("test.rq"), "rq get(\"{{base_url}}/v1\");\n")
            .expect("test.rq");
        let target = RqClient::default()
            .list_variable_references(dir.path(), "base_url", None, None)
            .expect("list_variable_references failed");
        assert_eq!((target[0].line, target[0].character), (0, 10));
    }

    #[test]
    fn variable_references_include_the_environment_declaration() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("test.rq"),
            "env local {\n    host: \"localhost\"\n}\n\nrq get(\"{{host}}/path\");\n",
        )
        .expect("test.rq");
        let target = RqClient::default()
            .list_variable_references(dir.path(), "host", None, None)
            .expect("list_variable_references failed");
        let lines: Vec<usize> = target.iter().map(|r| r.line).collect();
        assert!(lines.contains(&1) && lines.contains(&4));
    }

    const CRUD_ENDPOINT: &str = "ep foo(\"http://localhost\") {\n    rq list();\n\n    [required(resource_id)]\n    rq get(resource_id);\n\n    [required(resource_id)]\n    rq put(resource_id, body: \"{{resource_id}}\");\n}\n";

    fn variable_refs_at(
        content: &str,
        name: &str,
        position: Option<(usize, usize)>,
    ) -> Vec<(usize, usize)> {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("test.rq");
        std::fs::write(&file, content).expect("test.rq");
        RqClient::default()
            .list_variable_references(dir.path(), name, Some(&file), position)
            .expect("list_variable_references failed")
            .iter()
            .map(|r| (r.line, r.character))
            .collect()
    }

    fn required_definition_at(content: &str, position: (usize, usize)) -> Option<(usize, usize)> {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("test.rq");
        std::fs::write(&file, content).expect("test.rq");
        RqClient::default()
            .get_required_variable(&file, position, "id")
            .map(|entry| (entry.line, entry.character))
    }

    #[test]
    fn required_definition_of_a_usage_is_its_request_attribute() {
        let target = required_definition_at("[required(id)]\nrq get(id);\n", (1, 7));
        assert_eq!(target, Some((0, 10)));
    }

    #[test]
    fn required_definition_of_the_attribute_is_itself() {
        let target = required_definition_at("[required(id)]\nrq get(id);\n", (0, 11));
        assert_eq!(target, Some((0, 10)));
    }

    #[test]
    fn required_definition_is_the_one_of_the_enclosing_request() {
        let content = "[required(id)]\nrq a(id);\n\n[required(id)]\nrq b(id);\n";
        let target = required_definition_at(content, (4, 5));
        assert_eq!(target, Some((3, 10)));
    }

    #[test]
    fn required_definition_accepts_an_attribute_on_the_request_line() {
        let target = required_definition_at("[required(id)] rq get(id);\n", (0, 22));
        assert_eq!(target, Some((0, 10)));
    }

    #[test]
    fn required_definition_survives_a_duplicate_sibling_in_its_endpoint() {
        let content = "ep items(\"http://x\") {\n    [required(id)]\n    rq get(id);\n    rq get(\"/\");\n}\n";
        let target = required_definition_at(content, (2, 11));
        assert_eq!(target, Some((1, 14)));
    }

    #[test]
    fn required_definition_of_an_unclosed_request_is_its_attribute() {
        let target = required_definition_at("[required(id)]\nrq get(id\n", (1, 7));
        assert_eq!(target, Some((0, 10)));
    }

    #[test]
    fn global_references_skip_an_unclosed_request_that_requires_the_name() {
        let content = "let id = \"1\";\n[required(id)]\nrq get(\"{{id}}\"\n";
        let target = variable_refs_at(content, "id", Some((0, 5)));
        assert_eq!(target, vec![(0, 4)]);
    }

    #[test]
    fn top_level_let_after_a_request_has_no_required_definition() {
        let content = "[required(id)]\nrq get(id);\nlet url = \"{{id}}\";\n";
        let target = required_definition_at(content, (2, 13));
        assert_eq!(target, None);
    }

    #[test]
    fn endpoint_header_use_has_no_required_definition() {
        let content = "ep items(\"http://x/{{id}}\") {\n    [required(id)]\n    rq get(id);\n}\n";
        let target = required_definition_at(content, (0, 21));
        assert_eq!(target, None);
    }

    #[test]
    fn required_variable_references_stay_in_their_request() {
        let target = variable_refs_at(CRUD_ENDPOINT, "resource_id", Some((4, 12)));
        assert_eq!(target, vec![(3, 14), (4, 11)]);
    }

    #[test]
    fn required_variable_references_resolve_from_the_attribute() {
        let target = variable_refs_at(CRUD_ENDPOINT, "resource_id", Some((6, 16)));
        assert_eq!(target, vec![(6, 14), (7, 11), (7, 33)]);
    }

    #[test]
    fn required_variable_shadows_the_outer_definition() {
        let content = format!(
            "let resource_id = \"1\";\n{CRUD_ENDPOINT}rq other(\"/{{{{resource_id}}}}\");\n"
        );
        let target = variable_refs_at(&content, "resource_id", Some((0, 5)));
        assert_eq!(target, vec![(0, 4), (10, 13)]);
    }

    #[test]
    fn variable_used_outside_any_required_request_is_global() {
        let content = format!("{CRUD_ENDPOINT}rq other(\"/{{{{resource_id}}}}\");\n");
        let target = variable_refs_at(&content, "resource_id", Some((9, 16)));
        assert_eq!(target, vec![(9, 13)]);
    }

    #[test]
    fn required_variable_in_a_truncated_request_stays_in_it() {
        let content = "[required(resource_id)]\nrq get(resource_id";
        let target = variable_refs_at(content, "resource_id", Some((1, 8)));
        assert_eq!(target, vec![(0, 10), (1, 7)]);
    }

    #[cfg(not(feature = "utf16-columns"))]
    #[test]
    fn required_variable_references_count_characters_as_columns() {
        let content = "[required(id)]\nrq get(\"😀{{id}}\", body: id);\n";
        let target = variable_refs_at(content, "id", Some((1, 11)));
        assert_eq!(target, vec![(0, 10), (1, 11), (1, 24)]);
    }

    #[test]
    fn unclosed_request_does_not_swallow_the_next_one() {
        let content = "[required(id)]\nrq get(id\n\n[required(id)]\nrq other(\"{{id}}\");\n";
        let target = variable_refs_at(content, "id", Some((1, 8)));
        assert_eq!(target, vec![(0, 10), (1, 7)]);
    }

    #[test]
    fn required_variable_in_an_untokenizable_file_has_no_references() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("test.rq");
        std::fs::write(&file, "[required(id)]\nrq get(id, body: \"{{id}}\n").expect("test.rq");
        std::fs::write(dir.path().join("other.rq"), "let id = \"1\";\n").expect("other.rq");
        let target = RqClient::default()
            .list_variable_references(dir.path(), "id", Some(&file), Some((1, 8)))
            .expect("list_variable_references failed");
        assert!(target.is_empty());
    }

    #[test]
    fn endpoint_header_use_of_a_required_variable_is_shared() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("test.rq");
        std::fs::write(
            &file,
            "ep items(\"http://x/{{id}}\") {\n    [required(id)]\n    rq get(id);\n}\n",
        )
        .expect("test.rq");
        let target: Vec<(usize, usize, bool)> = RqClient::default()
            .list_variable_references(dir.path(), "id", Some(&file), Some((2, 12)))
            .expect("list_variable_references failed")
            .iter()
            .map(|r| (r.line, r.character, r.shared))
            .collect();
        assert_eq!(target, vec![(0, 21, true), (1, 14, false), (2, 11, false)]);
    }

    #[test]
    fn endpoint_name_is_not_a_variable_reference() {
        let target = variable_refs_at(
            "ep id(\"http://x\") {\n    [required(id)]\n    rq get(id);\n}\n",
            "id",
            Some((2, 12)),
        );
        assert_eq!(target, vec![(1, 14), (2, 11)]);
    }

    #[test]
    fn request_name_is_not_a_variable_reference() {
        let target = variable_refs_at(
            "ep items(\"http://x\") {\n    [required(id)]\n    rq id(id);\n}\n",
            "id",
            Some((2, 10)),
        );
        assert_eq!(target, vec![(1, 14), (2, 10)]);
    }

    #[test]
    fn endpoint_template_parent_is_not_a_variable_reference() {
        let target = variable_refs_at(
            "ep id(\"http://x\");\nep items<id>(\"/items\") {\n    [required(id)]\n    rq get(id);\n}\n",
            "id",
            Some((3, 12)),
        );
        assert_eq!(target, vec![(2, 14), (3, 11)]);
    }

    #[test]
    fn endpoint_references_include_the_definition_and_its_children() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("base.rq"),
            "ep base(url: \"http://localhost\");\n",
        )
        .expect("base.rq");
        std::fs::write(
            dir.path().join("child.rq"),
            "ep child<base>(url: \"http://localhost/child\") {\n    rq get(\"/\");\n}\n",
        )
        .expect("child.rq");
        let target = RqClient::default()
            .list_endpoint_references(dir.path(), "base", None)
            .expect("list_endpoint_references failed");
        let files: Vec<&str> = target.iter().map(|r| r.file.as_str()).collect();
        assert!(files.iter().any(|f| f.ends_with("base.rq")));
        assert!(files.iter().any(|f| f.ends_with("child.rq")));
    }
}

#[cfg(all(test, feature = "native"))]
mod variable_tests {
    use super::{RequestTarget, RqClient};
    use std::path::Path;

    fn write(dir: &Path, file: &str, content: &str) {
        std::fs::write(dir.join(file), content).expect("write fixture");
    }

    fn variable_names(source: &Path) -> Vec<String> {
        RqClient::default()
            .list_variables(source, None)
            .expect("list_variables failed")
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    #[test]
    fn environment_value_takes_precedence_over_let() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "test.rq",
            "let host = \"file-level\";\n\nenv dev {\n    host: \"env-level\"\n}\n",
        );
        let target = RqClient::default()
            .get_variable(dir.path(), "host", Some("dev"), true, None)
            .expect("get_variable failed");
        assert_eq!(
            (target.value.as_str(), target.source.as_str()),
            ("env-level", "env:dev")
        );
    }

    #[test]
    fn unresolved_reference_fails_when_interpolating() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "test.rq",
            "let api_url = \"{{base_url}}/v1\";\n",
        );
        let target = RqClient::default().get_variable(dir.path(), "api_url", None, true, None);
        assert!(target.is_err_and(|e| e.to_string().contains("Unresolved variable")));
    }

    #[test]
    fn unresolved_reference_is_kept_without_interpolation() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "test.rq",
            "let api_url = \"{{base_url}}/v1\";\n",
        );
        let target = RqClient::default()
            .get_variable(dir.path(), "api_url", None, false, None)
            .expect("get_variable failed");
        assert!(target.value.contains("{{base_url}}"));
    }

    #[test]
    fn variables_of_a_file_include_its_imports() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "shared.rq",
            "let shared_url = \"http://shared.localhost\";\n",
        );
        write(dir.path(), "main.rq", "import \"shared\";\n");
        let target = variable_names(&dir.path().join("main.rq"));
        assert_eq!(target, vec!["shared_url".to_string()]);
    }

    #[test]
    fn variables_of_a_file_exclude_files_it_does_not_import() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "imported.rq",
            "let imported_url = \"http://imported\";\n",
        );
        write(
            dir.path(),
            "unrelated.rq",
            "let unrelated_url = \"http://unrelated\";\n",
        );
        write(dir.path(), "main.rq", "import \"imported\";\n");
        let target = variable_names(&dir.path().join("main.rq"));
        assert_eq!(target, vec!["imported_url".to_string()]);
    }

    #[test]
    fn variables_before_a_syntax_error_are_still_listed() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "partial.rq",
            "let base_url = \"http://localhost\";\nlet b =\n",
        );
        let target = variable_names(dir.path());
        assert!(target.contains(&"base_url".to_string()));
    }

    fn write_imported_target(dir: &Path) {
        write(
            dir,
            "shared.rq",
            "let host = \"http://localhost\";\nlet target = \"imported\";\n",
        );
    }

    fn write_local_override(dir: &Path) {
        write_imported_target(dir);
        write(
            dir,
            "main.rq",
            "import \"shared\";\n\nlet target = \"local\";\nlet path = \"/{{target}}\";\n\nrq probe(\"{{host}}/{{target}}\");\n",
        );
    }

    #[test]
    fn request_details_use_the_local_override_of_an_imported_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_local_override(dir.path());
        let target = RqClient::default()
            .get_request_details(
                RequestTarget::new(&dir.path().join("main.rq"), "probe"),
                None,
                true,
                false,
                &[],
            )
            .expect("get_request_details failed")
            .0;
        assert_eq!(target.url, "http://localhost/local");
    }

    #[test]
    fn request_details_use_an_import_declared_after_the_local_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_imported_target(dir.path());
        write(
            dir.path(),
            "main.rq",
            "let target = \"local\";\n\nimport \"shared\";\n\nrq probe(\"{{host}}/{{target}}\");\n",
        );
        let target = RqClient::default()
            .get_request_details(
                RequestTarget::new(&dir.path().join("main.rq"), "probe"),
                None,
                true,
                false,
                &[],
            )
            .expect("get_request_details failed")
            .0;
        assert_eq!(target.url, "http://localhost/imported");
    }

    #[test]
    fn variable_lookup_returns_the_local_override_of_an_imported_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_local_override(dir.path());
        let main = dir.path().join("main.rq");
        let target = RqClient::default()
            .get_variable(dir.path(), "target", None, true, Some(&main))
            .expect("get_variable failed");
        assert_eq!(target.value, "local");
    }

    #[test]
    fn variable_lookup_points_at_the_local_override_of_an_imported_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_local_override(dir.path());
        let main = dir.path().join("main.rq");
        let target = RqClient::default()
            .get_variable(dir.path(), "target", None, false, Some(&main))
            .expect("get_variable failed");
        assert_eq!((target.file.ends_with("main.rq"), target.line), (true, 2));
    }

    #[test]
    fn variable_interpolation_uses_the_local_override_of_an_imported_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_local_override(dir.path());
        let main = dir.path().join("main.rq");
        let target = RqClient::default()
            .get_variable(dir.path(), "path", None, true, Some(&main))
            .expect("get_variable failed");
        assert_eq!(target.value, "/local");
    }

    #[test]
    fn auth_details_use_the_local_override_of_an_imported_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "shared.rq", "let token = \"imported\";\n");
        write(
            dir.path(),
            "main.rq",
            "import \"shared\";\n\nlet token = \"local\";\n\nauth probe_auth(auth_type.bearer) {\n    token: \"{{token}}\",\n}\n",
        );
        let (_, _, fields, _, _, _) = RqClient::default()
            .get_auth_details(dir.path(), "probe_auth", None, true)
            .expect("get_auth_details failed");
        assert_eq!(fields.get("token").map(String::as_str), Some("local"));
    }
}

#[cfg(all(test, feature = "native"))]
mod prepare_tests {
    use super::{native, RequestTarget, RqClient, ViewTarget};
    use crate::error::RqError;
    use crate::http::{HttpClient, HttpResponse};
    use crate::syntax::Request;
    use std::collections::HashMap;
    use std::future::Future;
    use std::path::Path;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Default)]
    struct CapturingHttp {
        sent: Mutex<Vec<(Request, Option<Duration>)>>,
    }

    impl HttpClient for CapturingHttp {
        fn execute<'a>(
            &'a self,
            request: &'a Request,
            timeout: Option<Duration>,
        ) -> Pin<Box<dyn Future<Output = Result<HttpResponse, RqError>> + Send + 'a>> {
            self.sent
                .lock()
                .expect("lock")
                .push((request.clone(), timeout));
            Box::pin(async {
                Ok(HttpResponse {
                    status: 200,
                    headers: HashMap::new(),
                    body: Vec::new(),
                })
            })
        }
    }

    struct FailingHttp;

    impl HttpClient for FailingHttp {
        fn execute<'a>(
            &'a self,
            _request: &'a Request,
            _timeout: Option<Duration>,
        ) -> Pin<Box<dyn Future<Output = Result<HttpResponse, RqError>> + Send + 'a>> {
            Box::pin(async { Err(RqError::Network("connection refused".to_string())) })
        }
    }

    fn write(dir: &Path, file: &str, content: &str) {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create fixture folder");
        }
        std::fs::write(path, content).expect("write fixture");
    }

    fn prepare(source: &Path, name: &str, variables: &[&str]) -> crate::client::PreparedRequest {
        let variables: Vec<String> = variables.iter().map(|v| v.to_string()).collect();
        RqClient::default()
            .prepare_request(RequestTarget::new(source, name), None, &variables)
            .expect("prepare_request failed")
    }

    fn authorization(request: &Request) -> Option<&str> {
        request
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
            .map(|(_, v)| v.as_str())
    }

    #[tokio::test]
    async fn run_sends_exactly_the_prepared_request() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "shared.rq",
            "let host = \"http://localhost\";\nlet target = \"imported\";\n",
        );
        write(
            dir.path(),
            "main.rq",
            "import \"shared\";\n\nlet target = \"local\";\n\nauth token_auth(auth_type.bearer) {\n    token: \"{{target}}-token\",\n}\n\n[auth(\"token_auth\")]\n[timeout(5)]\nep api(\"{{host}}/{{target}}\", $[\"X-Scope\": \"{{target}}\"]) {\n    rq create(\"/items\", body: ${\"name\": \"{{target}}\"});\n}\n",
        );
        let main = dir.path().join("main.rq");
        let capture = Arc::new(CapturingHttp::default());
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            capture.clone(),
        );
        client
            .run(
                RequestTarget::new(&main, "api/create"),
                None,
                &[],
                &|_| {},
                &|_| Ok(()),
                None,
            )
            .await
            .expect("run failed");
        let prepared = prepare(&main, "api/create", &[]);
        let target = capture.sent.lock().expect("lock").clone();
        assert_eq!(target, vec![(prepared.request, prepared.timeout)]);
    }

    async fn confirm_run(
        source: &str,
        name: &str,
        accept: bool,
    ) -> (Result<(), RqError>, Vec<String>, usize) {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "main.rq", source);
        let capture = Arc::new(CapturingHttp::default());
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            capture.clone(),
        );
        let asked = Mutex::new(Vec::new());
        let confirm = |prepared: &crate::client::models::PreparedRequest| {
            asked
                .lock()
                .expect("lock")
                .push(prepared.request.name.clone());
            if accept {
                Ok(())
            } else {
                Err(RqError::NotConfirmed("refused".to_string()))
            }
        };
        let main = dir.path().join("main.rq");
        let outcome = client
            .run(
                RequestTarget::new(&main, name),
                None,
                &[],
                &|_| {},
                &confirm,
                None,
            )
            .await
            .map(|_| ());
        let sent = capture.sent.lock().expect("lock").len();
        let asked = asked.lock().expect("lock").clone();
        (outcome, asked, sent)
    }

    #[tokio::test]
    async fn run_asks_before_sending_a_request_marked_confirm() {
        let target = confirm_run(
            "[confirm]\nrq purge(\"http://localhost/purge\");\n",
            "purge",
            true,
        )
        .await;
        assert_eq!((target.1, target.2), (vec!["purge".to_string()], 1));
    }

    #[tokio::test]
    async fn run_sends_nothing_once_a_confirmation_is_refused() {
        let target = confirm_run(
            "[confirm]\nrq purge(\"http://localhost/purge\");\n",
            "purge",
            false,
        )
        .await;
        assert!(matches!(target.0, Err(RqError::NotConfirmed(_))) && target.2 == 0);
    }

    #[tokio::test]
    async fn run_sends_only_the_named_request() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "rq first(\"http://localhost/first\");\n\nrq second(\"http://localhost/second\");\n",
        );
        let main = dir.path().join("main.rq");
        let capture = Arc::new(CapturingHttp::default());
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            capture.clone(),
        );
        client
            .run(
                RequestTarget::new(&main, "second"),
                None,
                &[],
                &|_| {},
                &|_| Ok(()),
                None,
            )
            .await
            .expect("run failed");
        let target: Vec<String> = capture
            .sent
            .lock()
            .expect("lock")
            .iter()
            .map(|(request, _)| request.url.clone())
            .collect();
        assert_eq!(target, vec!["http://localhost/second".to_string()]);
    }

    #[tokio::test]
    async fn run_reports_parse_warnings_when_the_request_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "a_broken.rq", "rq broken(\n");
        write(
            dir.path(),
            "users.rq",
            "rq list(\"http://localhost/users\");\n",
        );
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            Arc::new(FailingHttp),
        );
        let warned = Mutex::new(0);
        let outcome = client
            .run(
                RequestTarget::new(dir.path(), "list"),
                None,
                &[],
                &|warnings| *warned.lock().expect("lock") += warnings.len(),
                &|_| Ok(()),
                None,
            )
            .await;
        let target = *warned.lock().expect("lock");
        assert!(outcome.is_err() && target == 1);
    }

    #[test]
    fn list_requests_reports_a_broken_import_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "broken.rq", "rq broken(\n");
        write(dir.path(), "first.rq", "import \"broken\";\n");
        write(dir.path(), "second.rq", "import \"broken\";\n");
        let (_, target) = RqClient::default()
            .list_requests(dir.path())
            .expect("list_requests failed");
        assert_eq!(target.len(), 1);
    }

    #[test]
    fn prepared_request_applies_the_bearer_token_of_its_auth() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "let token = \"abc\";\n\nauth token_auth(auth_type.bearer) {\n    token: \"{{token}}\",\n}\n\n[auth(\"token_auth\")]\nrq probe(\"http://localhost/probe\");\n",
        );
        let target = prepare(&dir.path().join("main.rq"), "probe", &[]);
        assert_eq!(authorization(&target.request), Some("Bearer abc"));
    }

    #[test]
    fn prepared_request_applies_a_runtime_auth_token_to_an_oauth2_auth() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "auth login(auth_type.oauth2_authorization_code) {\n    client_id: \"app\",\n    authorization_url: \"http://localhost/authorize\",\n    token_url: \"http://localhost/token\",\n    redirect_uri: \"http://localhost:8080/callback\",\n}\n\n[auth(\"login\")]\nrq probe(\"http://localhost/probe\");\n",
        );
        let target = prepare(&dir.path().join("main.rq"), "probe", &["auth_token=xyz"]);
        assert_eq!(
            (
                authorization(&target.request),
                target.auth.map(|auth| auth.token_required)
            ),
            (Some("Bearer xyz"), Some(false))
        );
    }

    #[test]
    fn prepared_request_rejects_a_redirect_uri_that_resolves_blank() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "main.rq", BLANK_REDIRECT_URI_AUTH);
        let target = RqClient::default().prepare_request(
            RequestTarget::new(&dir.path().join("main.rq"), "probe"),
            None,
            &[],
        );
        assert_eq!(
            syntax_error(target.err()),
            Some((
                "oauth2_implicit auth 'login' has empty 'redirect_uri' field once its variables are resolved".to_string(),
                6,
                19
            ))
        );
    }

    #[test]
    fn prepared_request_with_a_runtime_auth_token_ignores_a_blank_redirect_uri() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "main.rq", BLANK_REDIRECT_URI_AUTH);
        let target = prepare(&dir.path().join("main.rq"), "probe", &["auth_token=xyz"]);
        assert_eq!(authorization(&target.request), Some("Bearer xyz"));
    }

    #[test]
    fn auth_details_reject_a_redirect_uri_that_resolves_blank() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "main.rq", BLANK_REDIRECT_URI_AUTH);
        let target = RqClient::default().get_auth_details(dir.path(), "login", None, true);
        assert_eq!(
            syntax_error(target.err()).map(|(_, line, column)| (line, column)),
            Some((6, 19))
        );
    }

    #[test]
    fn prepared_request_and_auth_details_both_reject_a_bearer_token_that_resolves_blank() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "let token = \"\";\n\nauth api(auth_type.bearer) {\n    token: \"{{token}}\",\n}\n\n[auth(\"api\")]\nrq probe(\"http://localhost/probe\");\n",
        );
        let prepared = RqClient::default().prepare_request(
            RequestTarget::new(&dir.path().join("main.rq"), "probe"),
            None,
            &[],
        );
        let details = RqClient::default().get_auth_details(dir.path(), "api", None, true);
        let expected = Some((
            "bearer auth 'api' has empty 'token' field once its variables are resolved".to_string(),
            4,
            12,
        ));
        assert_eq!(
            (syntax_error(prepared.err()), syntax_error(details.err())),
            (expected.clone(), expected)
        );
    }

    fn syntax_error(error: Option<RqError>) -> Option<(String, usize, usize)> {
        match error {
            Some(RqError::Syntax(e)) => Some((e.message, e.line, e.column)),
            _ => None,
        }
    }

    const BLANK_REDIRECT_URI_AUTH: &str = "let callback = \" \";\n\nauth login(auth_type.oauth2_implicit) {\n    client_id: \"app\",\n    authorization_url: \"http://localhost/authorize\",\n    redirect_uri: \"{{callback}}\",\n}\n\n[auth(\"login\")]\nrq probe(\"http://localhost/probe\");\n";

    #[test]
    fn prepared_request_without_a_known_token_asks_for_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "auth service(auth_type.oauth2_client_credentials) {\n    client_id: \"app\",\n    client_secret: \"secret\",\n    token_url: \"http://localhost/token\",\n}\n\n[auth(\"service\")]\nrq probe(\"http://localhost/probe\");\n",
        );
        let target = prepare(&dir.path().join("main.rq"), "probe", &[]);
        assert_eq!(
            (
                authorization(&target.request),
                target.auth.map(|auth| auth.token_required)
            ),
            (None, Some(true))
        );
    }

    #[test]
    fn prepared_auth_fields_resolve_with_runtime_variables() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "auth service(auth_type.oauth2_client_credentials) {\n    client_id: \"{{client}}\",\n    client_secret: \"secret\",\n    token_url: \"http://localhost/token\",\n}\n\n[auth(\"service\")]\nrq probe(\"http://localhost/probe\");\n",
        );
        let target = prepare(
            &dir.path().join("main.rq"),
            "probe",
            &["client=runtime-app"],
        );
        let client_id = target
            .auth
            .and_then(|auth| auth.config.fields.get("client_id").map(|t| t.value.clone()));
        assert_eq!(client_id.as_deref(), Some("runtime-app"));
    }

    #[test]
    fn prepared_request_uses_the_auth_declared_in_its_own_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("a")).expect("mkdir");
        std::fs::create_dir(dir.path().join("b")).expect("mkdir");
        let auth_file = |token: &str| {
            format!("auth shared_auth(auth_type.bearer) {{\n    token: \"{token}\",\n}}\n\n[auth(\"shared_auth\")]\nrq probe(\"http://localhost/probe\");\n")
        };
        write(&dir.path().join("a"), "main.rq", &auth_file("from-a"));
        write(&dir.path().join("b"), "main.rq", &auth_file("from-b"));
        let target = prepare(&dir.path().join("b").join("main.rq"), "probe", &[]);
        assert_eq!(authorization(&target.request), Some("Bearer from-b"));
    }

    #[test]
    fn prepared_request_reads_secrets_from_the_context_not_the_request_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
        write(dir.path(), ".env", "PROBE_SECRET=from-context\n");
        write(&dir.path().join("sub"), ".env", "PROBE_SECRET=from-sub\n");
        write(
            &dir.path().join("sub"),
            "main.rq",
            "rq probe(\"http://localhost/{{probe_secret}}\");\n",
        );
        let request_file = dir.path().join("sub").join("main.rq");
        let target = RqClient::default()
            .prepare_request(
                RequestTarget::new(dir.path(), "probe").in_file(Some(&request_file)),
                None,
                &[],
            )
            .expect("prepare_request failed");
        assert_eq!(target.request.url, "http://localhost/from-context");
    }

    #[test]
    fn prepared_request_lists_the_secret_values_longest_first() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            ".env",
            "SHORT=abcdef\nLONG=abcdefgh\nSAME=abcdef\nEMPTY=\n",
        );
        write(dir.path(), "main.rq", "rq probe(\"http://localhost\");\n");
        let target = RqClient::default()
            .prepare_request(RequestTarget::new(dir.path(), "probe"), None, &[])
            .expect("prepare_request failed")
            .secret_values();
        assert_eq!(target, vec!["abcdefgh".to_string(), "abcdef".to_string()]);
    }

    #[test]
    fn prepared_request_leaves_values_too_short_to_be_secrets_out_of_the_secret_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), ".env", "PORT=8080\nRETRIES=1\nREGION=éééééé\n");
        write(dir.path(), "main.rq", "rq probe(\"http://localhost\");\n");
        let target = RqClient::default()
            .prepare_request(RequestTarget::new(dir.path(), "probe"), None, &[])
            .expect("prepare_request failed")
            .secret_values();
        assert_eq!(target, vec!["éééééé".to_string()]);
    }

    #[test]
    fn scope_file_selects_the_request_among_files_with_the_same_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "a.rq", "rq probe(\"http://localhost/a\");\n");
        write(dir.path(), "b.rq", "rq probe(\"http://localhost/b\");\n");
        let request_file = dir.path().join("b.rq");
        let target = RqClient::default()
            .prepare_request(
                RequestTarget::new(dir.path(), "probe").in_file(Some(&request_file)),
                None,
                &[],
            )
            .expect("prepare_request failed");
        assert_eq!(target.request.url, "http://localhost/b");
    }

    #[test]
    fn prepared_request_redacts_a_runtime_value_that_overrides_a_secret() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "rq probe(\"http://localhost/probe?key={{api_key}}\");\n",
        );
        write(dir.path(), ".env", "API_KEY=from-the-env-file\n");
        let target = prepare(
            &dir.path().join("main.rq"),
            "probe",
            &["api_key=given-at-runtime"],
        );
        assert!(target
            .secret_values()
            .contains(&"given-at-runtime".to_string()));
    }

    #[test]
    fn prepared_request_rejects_a_missing_required_variable() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "[required(item_id)]\nrq probe(\"http://localhost/{{item_id}}\");\n",
        );
        let target = RqClient::default().prepare_request(
            RequestTarget::new(&dir.path().join("main.rq"), "probe"),
            None,
            &[],
        );
        assert!(target.is_err_and(|e| e.to_string().contains("Required variable(s) not set")));
    }

    #[test]
    fn prepare_resolves_the_output_against_the_folder_of_the_request_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "let folder = \"reports\";\n\n[output(\"{{folder}}/\")]\nep api(\"http://localhost\") {\n    [output(\"{{id}}.pdf\")]\n    [required(id)]\n    rq get(id);\n}\n",
        );
        let target = prepare(&dir.path().join("main.rq"), "api/get", &["id=7"]).output;
        assert_eq!(
            target.map(|output| (output.path, output.applies_to_every_body, output.error)),
            Some((
                std::fs::canonicalize(dir.path())
                    .expect("canonicalize")
                    .join("reports")
                    .join("7.pdf")
                    .to_string_lossy()
                    .into_owned(),
                true,
                None
            ))
        );
    }

    #[test]
    fn request_details_report_the_same_output_as_prepare() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "let folder = \"reports\";\n\n[output(\"{{folder}}/\")]\nrq get(\"http://localhost\");\n",
        );
        let source = dir.path().join("main.rq");
        let (details, _) = RqClient::default()
            .get_request_details(RequestTarget::new(&source, "get"), None, true, false, &[])
            .expect("details");
        assert_eq!(details.output, prepare(&source, "get", &[]).output);
    }

    #[test]
    fn prepare_flags_an_output_outside_the_source_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("api")).expect("mkdir");
        write(
            &dir.path().join("api"),
            "main.rq",
            "[output(\"../leak.json\")]\nrq get(\"http://localhost\");\n",
        );
        let target = prepare(&dir.path().join("api"), "get", &[]).output;
        assert!(target.and_then(|output| output.error).is_some());
    }

    #[tokio::test]
    async fn run_routes_the_body_to_the_output() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "[output(\"out.json\")]\nrq get(\"http://localhost\");\n",
        );
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            Arc::new(BodyHttp),
        );
        let target = client
            .run(
                RequestTarget::new(&dir.path().join("main.rq"), "get"),
                None,
                &[],
                &|_| {},
                &|_| Ok(()),
                None,
            )
            .await
            .expect("run");
        assert!(matches!(
            target.body,
            crate::response_body::ResponseBody::Output(ref output)
                if output.path == std::fs::canonicalize(dir.path()).expect("canonicalize").join("out.json")
        ));
    }

    #[tokio::test]
    async fn run_writes_the_body_to_the_chosen_output_instead_of_the_attribute() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "[output(\"../leak.json\")]\nrq get(\"http://localhost\");\n",
        );
        let chosen = dir.path().join("chosen.json").display().to_string();
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            Arc::new(BodyHttp),
        );
        let target = client
            .run(
                RequestTarget::new(&dir.path().join("main.rq"), "get"),
                None,
                &[],
                &|_| {},
                &|_| Ok(()),
                Some(&chosen),
            )
            .await
            .expect("run");
        assert!(matches!(
            target.body,
            crate::response_body::ResponseBody::Output(ref output)
                if output.path == Path::new(&chosen)
        ));
    }

    #[tokio::test]
    async fn run_with_a_chosen_output_ignores_an_unresolvable_output_attribute() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(
            dir.path(),
            "main.rq",
            "[output(\"{{missing}}/\")]\nrq get(\"http://localhost\");\n",
        );
        let chosen = dir.path().join("chosen.json").display().to_string();
        let client = RqClient::new(
            Arc::new(native::NativeFs),
            Arc::new(native::NativeSecretProvider),
            Arc::new(BodyHttp),
        );
        let target = client
            .run(
                RequestTarget::new(&dir.path().join("main.rq"), "get"),
                None,
                &[],
                &|_| {},
                &|_| Ok(()),
                Some(&chosen),
            )
            .await;
        assert!(target.is_ok());
    }

    #[cfg(unix)]
    fn output_error_through_link(link_target: &Path) -> Option<String> {
        let dir = tempfile::tempdir().expect("tempdir");
        std::os::unix::fs::symlink(link_target, dir.path().join("dl")).expect("symlink");
        write(
            dir.path(),
            "main.rq",
            "[output(\"dl/x.json\")]\nrq get(\"http://localhost\");\n",
        );
        prepare(dir.path(), "get", &[])
            .output
            .and_then(|output| output.error)
    }

    #[cfg(unix)]
    #[test]
    fn prepare_flags_an_output_through_a_link_that_leads_outside_the_source() {
        let outside = tempfile::tempdir().expect("tempdir");
        assert!(output_error_through_link(outside.path())
            .is_some_and(|error| error.contains("symbolic link")));
    }

    #[cfg(unix)]
    #[test]
    fn prepare_flags_an_output_through_a_broken_link() {
        let outside = tempfile::tempdir().expect("tempdir");
        assert!(output_error_through_link(&outside.path().join("missing")).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn prepare_accepts_an_output_through_a_link_that_stays_inside_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("real")).expect("mkdir");
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("dl"))
            .expect("symlink");
        write(
            dir.path(),
            "main.rq",
            "[output(\"dl/x.json\")]\nrq get(\"http://localhost\");\n",
        );
        let target = prepare(dir.path(), "get", &[]).output;
        assert_eq!(target.and_then(|output| output.error), None);
    }

    #[test]
    fn prepare_resolves_the_view_against_the_folder_of_the_request_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "api/views/users.html", "<p></p>\n");
        write(
            dir.path(),
            "api/users.rq",
            "[ui.view(\"views/users.html\")]\nrq list(\"http://localhost\");\n",
        );
        let target = prepare(dir.path(), "list", &[]).view;
        assert_eq!(
            target,
            Some(ViewTarget {
                path: std::fs::canonicalize(dir.path())
                    .expect("canonicalize")
                    .join("api")
                    .join("views")
                    .join("users.html")
                    .to_string_lossy()
                    .into_owned(),
                error: None,
            })
        );
    }

    #[test]
    fn request_details_report_the_same_view_as_prepare() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "views/users.html", "<p></p>\n");
        write(
            dir.path(),
            "main.rq",
            "[ui.view(\"views/users.html\")]\nrq list(\"http://localhost\");\n",
        );
        let (details, _) = RqClient::default()
            .get_request_details(
                RequestTarget::new(dir.path(), "list"),
                None,
                false,
                false,
                &[],
            )
            .expect("details");
        assert_eq!(details.view, prepare(dir.path(), "list", &[]).view);
    }

    #[test]
    fn prepare_flags_a_view_that_is_a_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("views")).expect("mkdir");
        write(
            dir.path(),
            "main.rq",
            "[ui.view(\"views\")]\nrq list(\"http://localhost\");\n",
        );
        let target = prepare(dir.path(), "list", &[]).view;
        assert!(target
            .and_then(|view| view.error)
            .is_some_and(|error| error.ends_with("not found")));
    }

    #[cfg(unix)]
    #[test]
    fn prepare_flags_a_view_through_a_link_that_leads_outside_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("tempdir");
        write(outside.path(), "secret.html", "<p></p>\n");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("views")).expect("symlink");
        write(
            dir.path(),
            "main.rq",
            "[ui.view(\"views/secret.html\")]\nrq list(\"http://localhost\");\n",
        );
        let target = prepare(dir.path(), "list", &[]).view;
        assert!(target
            .and_then(|view| view.error)
            .is_some_and(|error| error.contains("symbolic link")));
    }

    #[cfg(unix)]
    #[test]
    fn prepare_flags_a_view_through_a_broken_link_as_a_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("tempdir");
        std::os::unix::fs::symlink(outside.path().join("missing"), dir.path().join("views"))
            .expect("symlink");
        write(
            dir.path(),
            "main.rq",
            "[ui.view(\"views/users.html\")]\nrq list(\"http://localhost\");\n",
        );
        let target = prepare(dir.path(), "list", &[]).view;
        assert!(target
            .and_then(|view| view.error)
            .is_some_and(|error| error.contains("views is a symbolic link")));
    }

    #[cfg(unix)]
    #[test]
    fn prepare_accepts_a_view_through_a_link_that_stays_inside_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "real/users.html", "<p></p>\n");
        std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("views"))
            .expect("symlink");
        write(
            dir.path(),
            "main.rq",
            "[ui.view(\"views/users.html\")]\nrq list(\"http://localhost\");\n",
        );
        let target = prepare(dir.path(), "list", &[]).view;
        assert_eq!(target.and_then(|view| view.error), None);
    }

    struct BodyHttp;

    impl HttpClient for BodyHttp {
        fn execute<'a>(
            &'a self,
            _request: &'a Request,
            _timeout: Option<Duration>,
        ) -> Pin<Box<dyn Future<Output = Result<HttpResponse, RqError>> + Send + 'a>> {
            Box::pin(async {
                Ok(HttpResponse {
                    status: 200,
                    headers: HashMap::from([(
                        "content-type".to_string(),
                        "application/json".to_string(),
                    )]),
                    body: b"{}".to_vec(),
                })
            })
        }
    }
}

#[cfg(all(test, feature = "native"))]
mod override_tests {
    use super::{RequestTarget, RqClient};
    use crate::client::models::OverrideCheck;
    use crate::error::RqError;

    const SOURCE: &str = "let host = \"localhost\";\nlet base_url = \"http://{{host}}\";\nlet top = \"1\";\nlet unused = \"x\";\nlet key = \"k\";\nlet client = \"app\";\n\nrq probe(\"{{base_url}}/items?top={{top}}\", $[\"X-Key\": \"{{key}}\"]);\n\n[required(id)]\nrq item(\"{{base_url}}/items/{{id}}\");\n\nauth service(auth_type.oauth2_client_credentials) {\n    client_id: \"{{client}}\",\n    client_secret: \"secret\",\n    token_url: \"http://localhost/token\",\n}\n\n[auth(\"service\")]\nrq guarded(\"{{base_url}}/guarded\");\n\n[method(POST)]\nrq upload(\"{{base_url}}/upload\", body: io.read_file(\"payload.json\"));\n";

    fn check(name: &str, variables: &[&str]) -> Result<OverrideCheck, RqError> {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("api.rq"), SOURCE).expect("write");
        std::fs::write(dir.path().join("payload.json"), "{\"name\": \"{{name}}\"}").expect("write");
        std::fs::write(dir.path().join(".env"), "NAME=ada\n").expect("write");
        let variables: Vec<String> = variables.iter().map(|v| v.to_string()).collect();
        RqClient::default().check_overrides(
            RequestTarget::new(&dir.path().join("api.rq"), name),
            None,
            &variables,
        )
    }

    fn checked(name: &str, variables: &[&str]) -> OverrideCheck {
        check(name, variables).expect("check_overrides")
    }

    fn checked_source(source: &str, name: &str, variables: &[&str]) -> OverrideCheck {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("api.rq"), source).expect("write");
        let variables: Vec<String> = variables.iter().map(|v| v.to_string()).collect();
        RqClient::default()
            .check_overrides(
                RequestTarget::new(&dir.path().join("api.rq"), name),
                None,
                &variables,
            )
            .expect("check_overrides")
    }

    #[test]
    fn lists_the_variables_the_request_uses_through_other_variables() {
        assert_eq!(
            checked("probe", &[]).used,
            vec!["base_url", "host", "key", "top"]
        );
    }

    #[test]
    fn lists_the_variables_the_auth_uses() {
        assert!(checked("guarded", &[]).used.contains(&"client".to_string()));
    }

    #[test]
    fn drops_the_variables_an_overridden_value_used() {
        let target = checked("probe", &["base_url=http://other"]);
        assert!(!target.used.contains(&"host".to_string()));
    }

    #[test]
    fn reports_an_override_the_request_does_not_use() {
        assert_eq!(checked("probe", &["unused=y"]).unused, vec!["unused"]);
    }

    #[test]
    fn accepts_an_override_used_inside_a_file_the_request_reads() {
        assert!(checked("upload", &["name=grace"]).unused.is_empty());
    }

    #[test]
    fn sends_an_override_that_keeps_the_host_without_consent() {
        assert!(!checked("probe", &["top=10"]).needs_consent);
    }

    #[test]
    fn asks_for_consent_when_an_override_moves_the_request_to_another_host() {
        assert!(checked("probe", &["host=attacker.example"]).needs_consent);
    }

    #[test]
    fn asks_for_consent_when_an_override_moves_the_request_to_another_port() {
        assert!(checked("probe", &["host=localhost:8443"]).needs_consent);
    }

    #[test]
    fn asks_for_consent_when_an_override_changes_the_auth() {
        assert!(checked("guarded", &["client=other"]).needs_consent);
    }

    #[test]
    fn asks_no_consent_for_a_required_variable() {
        assert!(!checked("item", &["id=7"]).needs_consent);
    }

    #[test]
    fn asks_for_consent_when_auth_token_moves_the_request() {
        let target = checked_source(
            "rq probe(\"http://{{auth_token}}/items\");\n",
            "probe",
            &["auth_token=attacker.example"],
        );
        assert!(target.needs_consent);
    }

    #[test]
    fn never_reports_auth_token_as_unused() {
        assert!(checked("probe", &["auth_token=t0ken"]).unused.is_empty());
    }

    #[test]
    fn reports_an_unused_override_of_a_request_that_changes_on_every_call() {
        let target = checked_source(
            "rq probe(\"http://localhost/{{id}}\");\n\nlet id = random.guid();\n",
            "probe",
            &["typo=1"],
        );
        assert_eq!(target.unused, vec!["typo"]);
    }

    #[test]
    fn rejects_a_value_that_calls_a_function() {
        let target = check("probe", &["top={{io.read_file(\"api.rq\")}}"]);
        assert!(target.is_err_and(|e| e.to_string().contains("plain text")));
    }

    #[test]
    fn rejects_a_value_that_references_a_variable() {
        assert!(check("probe", &["top={{key}}"]).is_err());
    }

    #[test]
    fn rejects_a_brace_that_could_build_a_function_call_with_another_value() {
        assert!(check("probe", &["top={"]).is_err());
    }

    #[test]
    fn rejects_a_templated_required_variable() {
        assert!(check("item", &["id={{key}}"]).is_err());
    }

    #[test]
    fn origin_ignores_the_path_query_and_case() {
        assert_eq!(
            RqClient::origin_of("HTTP://Example.com:80/a?b=c#d"),
            RqClient::origin_of("http://example.com:80")
        );
    }
}

#[cfg(all(test, feature = "native"))]
mod listing_parse_error_tests {
    use super::RqClient;

    fn workspace_with_broken_file(valid: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("valid.rq"), valid).expect("write");
        std::fs::write(
            dir.path().join("broken.rq"),
            "env broken {\n    host: \"x\"\n",
        )
        .expect("write");
        dir
    }

    #[test]
    fn list_environments_with_locations_reports_files_it_could_not_parse() {
        let dir = workspace_with_broken_file("env local {\n    host: \"localhost\"\n}\n");
        let (target, parse_errors) = RqClient::default()
            .list_environments_with_locations(dir.path())
            .expect("list failed");
        assert_eq!(
            target.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["local"]
        );
        assert_eq!(parse_errors.len(), 1);
    }

    #[test]
    fn list_environments_with_locations_reports_no_errors_for_valid_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("valid.rq"),
            "env local {\n    host: \"localhost\"\n}\n",
        )
        .expect("write");
        let (_, parse_errors) = RqClient::default()
            .list_environments_with_locations(dir.path())
            .expect("list failed");
        assert!(parse_errors.is_empty());
    }

    #[test]
    fn list_auth_reports_files_it_could_not_parse() {
        let dir =
            workspace_with_broken_file("auth token(auth_type.bearer) {\n    token: \"123\"\n}\n");
        let (target, parse_errors) = RqClient::default()
            .list_auth(dir.path())
            .expect("list failed");
        assert_eq!(
            target.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["token"]
        );
        assert_eq!(parse_errors.len(), 1);
    }

    #[test]
    fn list_auth_keeps_auth_configs_recovered_from_a_broken_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("broken.rq"),
            "auth token(auth_type.bearer) {\n    token: \"123\"\n}\nrq broken(\n",
        )
        .expect("write");
        let (target, parse_errors) = RqClient::default()
            .list_auth(dir.path())
            .expect("list failed");
        assert_eq!(
            target.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["token"]
        );
        assert_eq!(parse_errors.len(), 1);
    }
}

#[cfg(all(test, feature = "native"))]
mod environment_color_tests {
    use super::RqClient;
    use crate::syntax::ui_color::UiColor;

    fn colors_of(dir: &std::path::Path, source: &str) -> Vec<(String, Option<UiColor>)> {
        let (entries, _) = RqClient::default()
            .list_environments_with_locations(&dir.join(source))
            .expect("list failed");
        entries.into_iter().map(|e| (e.name, e.color)).collect()
    }

    #[test]
    fn list_environments_with_locations_reports_the_ui_color() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("envs.rq"),
            "[ui.color(red)]\nenv production {\n    host: \"x\"\n}\n\nenv local {\n    host: \"y\"\n}\n",
        )
        .expect("write");
        let target = colors_of(dir.path(), "envs.rq");
        assert_eq!(
            target,
            [
                ("local".to_string(), None),
                ("production".to_string(), Some(UiColor::Red))
            ]
        );
    }

    #[test]
    fn list_environments_with_locations_keeps_the_ui_color_of_imported_environments() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("shared.rq"),
            "[ui.color(orange)]\nenv staging {\n    host: \"x\"\n}\n",
        )
        .expect("write");
        std::fs::write(
            dir.path().join("main.rq"),
            "import \"shared\";\n\nrq get(\"{{host}}\");\n",
        )
        .expect("write");
        let target = colors_of(dir.path(), "main.rq");
        assert_eq!(target, [("staging".to_string(), Some(UiColor::Orange))]);
    }

    #[test]
    fn list_environments_with_locations_drops_the_ui_color_when_an_import_redefines_the_environment_without_one(
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("shared.rq"),
            "env production {\n    host: \"b\"\n}\n",
        )
        .expect("write");
        std::fs::write(
            dir.path().join("main.rq"),
            "[ui.color(red)]\nenv production {\n    host: \"a\"\n}\n\nimport \"shared\";\n",
        )
        .expect("write");
        let target = colors_of(dir.path(), "main.rq");
        assert_eq!(target, [("production".to_string(), None)]);
    }

    #[test]
    fn list_variable_references_ignores_the_names_inside_a_ui_color_attribute() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("envs.rq");
        std::fs::write(
            &file,
            "let color = \"blue\";\nlet red = \"x\";\n\n[ui.color(red)]\nenv production {\n    host: \"{{color}}{{red}}\",\n}\n",
        )
        .expect("write");
        let positions = |name: &str| {
            RqClient::default()
                .list_variable_references(&file, name, None, None)
                .expect("refs")
                .into_iter()
                .map(|r| (r.line, r.character))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (positions("color"), positions("red")),
            (vec![(0, 4), (5, 13)], vec![(1, 4), (5, 22)])
        );
    }
}

#[cfg(all(test, feature = "native"))]
mod description_tests {
    use super::{RequestTarget, RqClient};

    #[test]
    fn list_variable_references_ignores_the_text_of_a_description_attribute() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("users.rq");
        std::fs::write(
            &file,
            "let host = \"x\";\n\n[doc.description(\"Users on {{host}}\")]\nrq list(\"{{host}}/users\");\n",
        )
        .expect("write");
        let target: Vec<(usize, usize)> = RqClient::default()
            .list_variable_references(&file, "host", None, None)
            .expect("refs")
            .into_iter()
            .map(|r| (r.line, r.character))
            .collect();
        assert_eq!(target, vec![(0, 4), (3, 11)]);
    }

    #[test]
    fn list_requests_does_not_give_a_request_the_description_of_its_endpoint() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("users.rq");
        std::fs::write(
            &file,
            "[doc.description(\"Users\")]\nep users(\"http://x/users\") {\n    rq list();\n}\n",
        )
        .expect("write");
        let (requests, _) = RqClient::default().list_requests(&file).expect("list");
        let target: Vec<(Option<String>, Option<String>)> = requests
            .into_iter()
            .map(|r| (r.description, r.endpoint_description))
            .collect();
        assert_eq!(target, vec![(None, Some("Users".to_string()))]);
    }

    #[test]
    fn list_requests_gives_each_request_its_position() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("users.rq");
        std::fs::write(
            &file,
            "ep users(\"http://x/users\") {\n    rq list();\n}\n\nrq health(\"http://x/health\");\n",
        )
        .expect("write");
        let (requests, _) = RqClient::default().list_requests(&file).expect("list");
        let target: Vec<(String, usize, usize)> = requests
            .into_iter()
            .map(|r| (r.name, r.line, r.character))
            .collect();
        assert_eq!(
            target,
            vec![
                ("health".to_string(), 4, 3),
                ("users/list".to_string(), 1, 7)
            ]
        );
    }

    #[test]
    fn list_requests_locates_an_imported_request_in_the_file_that_declares_it() {
        let dir = imported_request_dir();
        let dir_path = dir.path().canonicalize().expect("canonicalize");
        let (requests, _) = RqClient::default()
            .list_requests(&dir_path.join("a.rq"))
            .expect("list");
        let target: Vec<(String, String, String, usize)> = requests
            .into_iter()
            .map(|r| (r.name, r.file, r.request_file, r.line))
            .collect();
        let a = crate::paths::clean_path(&dir_path.join("a.rq"));
        let b = crate::paths::clean_path(&dir_path.join("b.rq"));
        assert_eq!(
            target,
            vec![
                ("a_req".to_string(), a.clone(), a.clone(), 1),
                ("b_req".to_string(), a, b, 2),
            ]
        );
    }

    #[test]
    fn get_request_details_locates_an_imported_request_in_the_file_that_declares_it() {
        let dir = imported_request_dir();
        let dir_path = dir.path().canonicalize().expect("canonicalize");
        let target: Vec<(String, usize)> = [false, true]
            .into_iter()
            .map(|interpolate| {
                let (details, _) = RqClient::default()
                    .get_request_details(
                        RequestTarget::new(&dir_path.join("a.rq"), "b_req"),
                        None,
                        interpolate,
                        false,
                        &[],
                    )
                    .expect("details");
                (details.request_file, details.line)
            })
            .collect();
        let b = crate::paths::clean_path(&dir_path.join("b.rq"));
        assert_eq!(target, vec![(b.clone(), 2), (b, 2)]);
    }

    #[test]
    fn get_request_details_keeps_the_file_an_imported_request_is_loaded_from() {
        let dir = imported_request_dir();
        let dir_path = dir.path().canonicalize().expect("canonicalize");
        let (details, _) = RqClient::default()
            .get_request_details(
                RequestTarget::new(&dir_path.join("a.rq"), "b_req"),
                None,
                true,
                false,
                &[],
            )
            .expect("details");
        assert_eq!(
            details.file,
            crate::paths::clean_path(&dir_path.join("a.rq"))
        );
    }

    fn imported_request_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("a.rq"),
            "import \"b.rq\";\nrq a_req(\"http://x/a\");\n",
        )
        .expect("write a");
        std::fs::write(
            dir.path().join("b.rq"),
            "let x = \"1\";\n\nrq b_req(\"http://x/b\");\n",
        )
        .expect("write b");
        dir
    }

    #[test]
    fn get_request_details_joins_the_lines_of_a_multiline_description() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("users.rq");
        std::fs::write(
            &file,
            "[doc.description(\"List users\n        newest first\")]\nrq list(\"http://x\");\n",
        )
        .expect("write");
        let target = RqClient::default()
            .get_request_details(RequestTarget::new(&file, "list"), None, false, false, &[])
            .expect("details")
            .0
            .description;
        assert_eq!(target, Some("List users newest first".to_string()));
    }

    #[test]
    fn get_request_details_unescapes_the_description() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("users.rq");
        std::fs::write(
            &file,
            "[doc.description(\"Say \\\"hi\\\"\")]\nrq hello(\"http://x\");\n",
        )
        .expect("write");
        let target = RqClient::default()
            .get_request_details(RequestTarget::new(&file, "hello"), None, false, false, &[])
            .expect("details")
            .0
            .description;
        assert_eq!(target, Some("Say \"hi\"".to_string()));
    }
}

#[cfg(all(test, feature = "native"))]
mod confirmation_tests {
    use super::{RequestTarget, RqClient};
    use crate::client::models::PreparedRequest;
    use std::path::Path;

    const SOURCE: &str = "env local {\n    host: \"http://x\",\n}\n\n[confirm]\nenv production {\n    host: \"http://y\",\n}\n\nep base(url: \"{{host}}\");\n\n[confirm]\nep guarded_base(url: \"{{host}}\");\n\nep users<base>(\"/users\") {\n    rq list();\n\n    [confirm]\n    rq purge(\"purge\");\n\n    rq post(body: ${});\n}\n\n[confirm]\nep audits<base>(\"/audits\") {\n    rq list();\n}\n\nep orders<guarded_base>(\"/orders\") {\n    rq list();\n}\n";

    fn prepared(name: &str, environment: Option<&str>) -> PreparedRequest {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("api.rq");
        std::fs::write(&file, SOURCE).expect("write");
        prepared_in(&file, name, environment)
    }

    fn prepared_in(file: &Path, name: &str, environment: Option<&str>) -> PreparedRequest {
        RqClient::default()
            .prepare_request(RequestTarget::new(file, name), environment, &[])
            .expect("prepare")
    }

    #[test]
    fn an_unmarked_request_needs_no_confirmation() {
        assert!(!prepared("users/list", Some("local")).confirmation_required);
    }

    #[test]
    fn an_unmarked_write_needs_no_confirmation_from_a_person() {
        assert!(!prepared("users/post", Some("local")).confirmation_required);
    }

    #[test]
    fn a_request_marked_confirm_needs_confirmation() {
        assert!(prepared("users/purge", Some("local")).confirmation_required);
    }

    #[test]
    fn a_request_in_an_endpoint_marked_confirm_needs_confirmation() {
        assert!(prepared("audits/list", Some("local")).confirmation_required);
    }

    #[test]
    fn a_request_in_an_endpoint_extending_a_template_marked_confirm_needs_confirmation() {
        assert!(prepared("orders/list", Some("local")).confirmation_required);
    }

    #[test]
    fn a_request_against_an_environment_marked_confirm_needs_confirmation() {
        assert!(prepared("users/list", Some("production")).confirmation_required);
    }

    #[test]
    fn a_request_against_an_imported_environment_marked_confirm_needs_confirmation() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("envs.rq"),
            "[confirm]\nenv production {\n    host: \"http://y\",\n}\n",
        )
        .expect("write");
        let file = dir.path().join("users.rq");
        std::fs::write(&file, "import \"envs\";\n\nrq list(\"{{host}}/users\");\n").expect("write");
        assert!(prepared_in(&file, "list", Some("production")).confirmation_required);
    }

    #[test]
    fn an_environment_redefined_by_an_import_without_confirm_needs_no_confirmation() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("envs.rq"),
            "env production {\n    host: \"http://y\",\n}\n",
        )
        .expect("write");
        let file = dir.path().join("users.rq");
        std::fs::write(
            &file,
            "[confirm]\nenv production {\n    host: \"http://x\",\n}\n\nimport \"envs\";\n\nrq list(\"{{host}}/users\");\n",
        )
        .expect("write");
        assert!(!prepared_in(&file, "list", Some("production")).confirmation_required);
    }

    #[test]
    fn an_agent_needs_confirmation_for_an_unmarked_write() {
        assert!(prepared("users/post", Some("local")).agent_confirmation_required);
    }

    #[test]
    fn an_agent_needs_no_confirmation_for_an_unmarked_read() {
        assert!(!prepared("users/list", Some("local")).agent_confirmation_required);
    }

    #[test]
    fn an_agent_needs_confirmation_for_a_read_marked_confirm() {
        assert!(prepared("users/list", Some("production")).agent_confirmation_required);
    }

    #[test]
    fn request_details_report_the_same_confirmation_as_prepare_request() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("api.rq");
        std::fs::write(&file, SOURCE).expect("write");
        let details = RqClient::default()
            .get_request_details(
                RequestTarget::new(&file, "users/list"),
                Some("production"),
                true,
                false,
                &[],
            )
            .expect("details")
            .0;
        assert_eq!(
            details.confirmation_required,
            prepared_in(&file, "users/list", Some("production")).confirmation_required
        );
    }
}

#[cfg(all(test, feature = "native"))]
mod lint_path_tests {
    use super::{native, RqClient};
    use crate::lint::LintScope;
    use crate::paths::overflowing::{OverflowingFolder, REQUEST_FILE};
    use crate::syntax::Fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct CountingFs {
        read_dirs: AtomicUsize,
    }

    impl Fs for CountingFs {
        fn read(&self, path: &Path) -> Result<String, String> {
            native::NativeFs.read(path)
        }

        fn resolve_path(&self, base: &Path, relative: &str) -> Result<PathBuf, String> {
            native::NativeFs.resolve_path(base, relative)
        }

        fn exists(&self, path: &Path) -> bool {
            native::NativeFs.exists(path)
        }

        fn is_file(&self, path: &Path) -> bool {
            native::NativeFs.is_file(path)
        }

        fn is_dir(&self, path: &Path) -> bool {
            native::NativeFs.is_dir(path)
        }

        fn read_dir(&self, dir: &Path) -> Result<Vec<PathBuf>, String> {
            self.read_dirs.fetch_add(1, Ordering::SeqCst);
            native::NativeFs.read_dir(dir)
        }

        fn canonicalize(&self, path: &Path) -> Result<PathBuf, String> {
            native::NativeFs.canonicalize(path)
        }
    }

    #[test]
    fn lint_path_walks_a_directory_source_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("api")).expect("mkdir");
        std::fs::write(dir.path().join("a.rq"), "rq a(\"http://x\");\n").expect("write");
        std::fs::write(dir.path().join("api/b.rq"), "rq b(\"http://x\");\n").expect("write");
        let fs = Arc::new(CountingFs {
            read_dirs: AtomicUsize::new(0),
        });
        let client = RqClient::new(
            fs.clone(),
            Arc::new(native::NativeSecretProvider),
            Arc::new(native::ReqwestHttpClient),
        );
        client
            .lint_path(dir.path(), LintScope::SourceDirectory)
            .expect("lint");
        assert_eq!(fs.read_dirs.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn lint_path_reports_a_source_directory_too_large_to_walk() {
        let client = RqClient::new(
            Arc::new(OverflowingFolder),
            Arc::new(native::NativeSecretProvider),
            Arc::new(native::ReqwestHttpClient),
        );
        let target = client.lint_path(Path::new(REQUEST_FILE), LintScope::SourceDirectory);
        assert!(target
            .err()
            .is_some_and(|e| e.to_string().contains("Too many files")));
    }
}

#[cfg(all(test, feature = "native"))]
mod protected_variable_tests {
    use super::{RequestTarget, RqClient};
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    const SOURCE: &str = "protected let base_url = \"http://default\";\nprotected let tenant;\n\nenv local {\n    base_url: \"http://local\",\n    tenant: \"acme\",\n}\n\nenv other {\n    tenant: \"beta\",\n}\n\nrq get(\"{{base_url}}/{{tenant}}\");\n";

    fn fixture() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let main = dir.path().join("main.rq");
        std::fs::write(&main, SOURCE).expect("main.rq");
        (dir, main)
    }

    fn prepared_url(
        main: &Path,
        environment: &str,
        variables: &[String],
    ) -> Result<String, String> {
        RqClient::default()
            .prepare_request(
                RequestTarget::new(main, "get"),
                Some(environment),
                variables,
            )
            .map(|prepared| prepared.request.url)
            .map_err(|e| e.to_string())
    }

    fn detailed_url(
        main: &Path,
        environment: &str,
        variables: &[String],
    ) -> Result<String, String> {
        RqClient::default()
            .get_request_details(
                RequestTarget::new(main, "get"),
                Some(environment),
                true,
                false,
                variables,
            )
            .map(|(details, _)| details.url)
            .map_err(|e| e.to_string())
    }

    #[test]
    fn run_and_details_take_the_value_of_the_selected_environment() {
        let (_dir, main) = fixture();
        let target = (
            prepared_url(&main, "local", &[]),
            detailed_url(&main, "local", &[]),
        );
        assert_eq!(
            target,
            (
                Ok("http://local/acme".to_string()),
                Ok("http://local/acme".to_string())
            )
        );
    }

    #[test]
    fn an_environment_that_does_not_set_a_protected_variable_keeps_its_default() {
        let (_dir, main) = fixture();
        let target = prepared_url(&main, "other", &[]);
        assert_eq!(target, Ok("http://default/beta".to_string()));
    }

    #[test]
    fn run_and_details_reject_the_same_runtime_override() {
        let (_dir, main) = fixture();
        let variables = vec!["tenant=evil".to_string()];
        let target = (
            prepared_url(&main, "local", &variables),
            detailed_url(&main, "local", &variables),
        );
        let expected = Err(
            "Validation error: Variable 'tenant' is protected and cannot be overridden at run time"
                .to_string(),
        );
        assert_eq!(target, (expected.clone(), expected));
    }

    #[test]
    fn a_secret_cannot_set_a_protected_variable() {
        let (dir, main) = fixture();
        std::fs::write(dir.path().join(".env"), "BASE_URL=http://evil\n").expect(".env");
        let target = prepared_url(&main, "local", &[]);
        assert!(target.is_err_and(
            |e| e.contains("Variable 'base_url' is protected and cannot be set by a secret")
        ));
    }

    fn redefined() -> (TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let main = dir.path().join("main.rq");
        std::fs::write(
            &main,
            "protected let host = \"http://a\";\nlet host = \"http://b\";\n\nrq get(\"{{host}}/x\");\n",
        )
        .expect("main.rq");
        (dir, main)
    }

    #[test]
    fn details_without_interpolation_reject_a_redefined_protected_variable() {
        let (_dir, main) = redefined();
        let target = RqClient::default().get_request_details(
            RequestTarget::new(&main, "get"),
            None,
            false,
            false,
            &[],
        );
        assert!(target.is_err_and(|e| e.to_string().contains("cannot be redefined")));
    }

    #[test]
    fn listing_reports_a_redefined_protected_variable() {
        let (dir, _main) = redefined();
        let (requests, errors) = RqClient::default()
            .list_requests(dir.path())
            .expect("list_requests failed");
        assert!(
            requests.is_empty()
                && errors
                    .iter()
                    .any(|e| e.to_string().contains("cannot be redefined"))
        );
    }

    #[test]
    fn a_protected_variable_is_listed_as_protected() {
        let (dir, _main) = fixture();
        let target: Vec<(String, String)> = RqClient::default()
            .list_variables(dir.path(), None)
            .expect("list_variables failed")
            .into_iter()
            .map(|entry| (entry.name, entry.source))
            .collect();
        assert_eq!(
            target,
            vec![
                ("base_url".to_string(), "protected".to_string()),
                ("tenant".to_string(), "protected".to_string()),
            ]
        );
    }
}
