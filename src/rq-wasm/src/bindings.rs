use crate::{WasmFs, WasmHttpClient, WasmSecretProvider};
use rq_lib::client::models::{
    AuthListEntry, EndpointEntry, EnvironmentEntry, ReferenceLocation, RequestInfo, RequestTarget,
    VariableEntry, ViewTarget,
};
use rq_lib::error::RqError;
use rq_lib::logger::Logger;
use rq_lib::response_body::{BodyFileInfo, OutputSkipped, OutputTarget, ResponseBody};
use rq_lib::RqClient;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use wasm_bindgen::prelude::*;

static DEBUG_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn make_client(
    files: HashMap<String, String>,
    secrets: WasmSecretProvider,
    source: &str,
) -> RqClient {
    RqClient::new(
        Arc::new(WasmFs::with_root(files, Path::new(source))),
        Arc::new(secrets),
        Arc::new(WasmHttpClient),
    )
}

fn parse_files(files_json: &str) -> Result<HashMap<String, String>, JsError> {
    serde_json::from_str(files_json).map_err(|e| JsError::new(&format!("Invalid files map: {e}")))
}

fn parse_secrets(secrets_json: &str) -> WasmSecretProvider {
    #[derive(serde::Deserialize, Default)]
    struct SecretsInput {
        env_file: Option<String>,
        #[serde(default)]
        os_vars: Vec<(String, String)>,
    }
    let input: SecretsInput = serde_json::from_str(secrets_json).unwrap_or_default();
    WasmSecretProvider::new(input.env_file, input.os_vars)
}

fn parse_variables(variables_json: Option<&str>) -> Result<Vec<String>, JsError> {
    match variables_json {
        Some(s) => serde_json::from_str(s)
            .map_err(|e| JsError::new(&format!("Invalid variables_json: {e}"))),
        None => Ok(Vec::new()),
    }
}

fn rq_err(e: RqError) -> JsError {
    JsError::new(&e.to_string())
}

#[derive(Serialize)]
struct CheckError {
    file: String,
    line: usize,
    column: usize,
    message: String,
}

#[derive(Serialize)]
struct CheckResult {
    errors: Vec<CheckError>,
}

#[derive(Serialize)]
struct ParseDiagnostic {
    severity: &'static str,
    message: String,
    line: usize,
    column: usize,
    file: String,
}

#[derive(Serialize)]
struct ListRequestsResult {
    requests: Vec<RequestInfo>,
    parse_errors: Vec<ParseDiagnostic>,
}

#[derive(Serialize)]
struct ListAuthResult {
    auth: Vec<AuthListEntry>,
    parse_errors: Vec<ParseDiagnostic>,
}

#[derive(Serialize)]
struct ListEnvironmentsResult {
    environments: Vec<EnvironmentEntry>,
    parse_errors: Vec<ParseDiagnostic>,
}

#[derive(Serialize)]
struct RequestDetailsJson {
    #[serde(rename = "Request")]
    name: String,
    #[serde(rename = "Description", skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(rename = "URL")]
    url: String,
    #[serde(rename = "Method")]
    method: String,
    #[serde(rename = "Headers")]
    headers: HashMap<String, String>,
    #[serde(rename = "Body", skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    #[serde(rename = "Timeout", skip_serializing_if = "Option::is_none")]
    timeout: Option<String>,
    #[serde(rename = "Auth", skip_serializing_if = "Option::is_none")]
    auth: Option<AuthRef>,
    #[serde(rename = "RequiredVariables", skip_serializing_if = "Vec::is_empty")]
    required_variables: Vec<String>,
    #[serde(rename = "ConfirmationRequired")]
    confirmation_required: bool,
    #[serde(rename = "Output", skip_serializing_if = "Option::is_none")]
    output: Option<OutputTarget>,
    #[serde(rename = "View", skip_serializing_if = "Option::is_none")]
    view: Option<ViewTarget>,
    file: String,
    request_file: String,
    line: usize,
    character: usize,
}

#[derive(Serialize)]
struct PreparedRequestJson {
    name: String,
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    timeout_ms: Option<u64>,
    auth: Option<PreparedAuthJson>,
    confirmation_required: bool,
    agent_confirmation_required: bool,
    secret_values: Vec<String>,
    output: Option<OutputTarget>,
    view: Option<ViewTarget>,
}

#[derive(Serialize)]
struct PreparedAuthJson {
    name: String,
    auth_type: String,
    fields: HashMap<String, String>,
    file: String,
    line: usize,
    character: usize,
    token_required: bool,
}

#[derive(Serialize)]
struct AuthRef {
    name: String,
    #[serde(rename = "type")]
    auth_type: String,
}

#[derive(Serialize)]
struct AuthDetailsJson {
    #[serde(rename = "Auth Configuration")]
    name: String,
    #[serde(rename = "Type")]
    auth_type: String,
    #[serde(rename = "Environment", skip_serializing_if = "Option::is_none")]
    environment: Option<String>,
    #[serde(rename = "Fields")]
    fields: HashMap<String, String>,
    file: String,
    line: usize,
    character: usize,
}

#[wasm_bindgen]
pub fn list_requests(
    files_json: &str,
    secrets_json: &str,
    source: &str,
) -> Result<String, JsError> {
    let (requests, parse_errors) = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_requests(Path::new(source))
    .map_err(rq_err)?;
    let result = ListRequestsResult {
        requests,
        parse_errors: parse_diagnostics(parse_errors, source),
    };
    serde_json::to_string(&result).map_err(|e| JsError::new(&e.to_string()))
}

fn parse_diagnostics(errors: Vec<RqError>, source: &str) -> Vec<ParseDiagnostic> {
    errors
        .into_iter()
        .map(|e| parse_diagnostic(e, source))
        .collect()
}

fn parse_diagnostic(error: RqError, source: &str) -> ParseDiagnostic {
    match error {
        RqError::Syntax(se) => ParseDiagnostic {
            severity: "error",
            message: se.message,
            line: se.line,
            column: se.column,
            file: se.file_path.unwrap_or_else(|| source.to_string()),
        },
        other => ParseDiagnostic {
            severity: "error",
            message: other.to_string(),
            line: 0,
            column: 0,
            file: source.to_string(),
        },
    }
}

#[wasm_bindgen]
pub fn list_auth(files_json: &str, secrets_json: &str, source: &str) -> Result<String, JsError> {
    let (auth, parse_errors) = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_auth(Path::new(source))
    .map_err(rq_err)?;
    let result = ListAuthResult {
        auth,
        parse_errors: parse_diagnostics(parse_errors, source),
    };
    serde_json::to_string(&result).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn list_environments(
    files_json: &str,
    secrets_json: &str,
    source: &str,
) -> Result<String, JsError> {
    let (environments, parse_errors) = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_environments_with_locations(Path::new(source))
    .map_err(rq_err)?;
    let result = ListEnvironmentsResult {
        environments,
        parse_errors: parse_diagnostics(parse_errors, source),
    };
    serde_json::to_string(&result).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn list_endpoints(
    files_json: &str,
    secrets_json: &str,
    source: &str,
) -> Result<String, JsError> {
    let entries: Vec<EndpointEntry> = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_endpoints(Path::new(source))
    .map_err(rq_err)?;
    serde_json::to_string(&entries).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn list_variables(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    env: Option<String>,
) -> Result<String, JsError> {
    let entries: Vec<VariableEntry> = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_variables(Path::new(source), env.as_deref())
    .map_err(rq_err)?;
    serde_json::to_string(&entries).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn lint(files_json: &str, workspace: Option<String>) -> Result<String, JsError> {
    let files = parse_files(files_json)?;
    let drafts: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    let workspace = workspace.as_deref().map(Path::new);
    let fs = match workspace {
        Some(root) => WasmFs::with_root(files.clone(), root),
        None => WasmFs::new(files.clone()),
    };
    let results = rq_lib::lint::lint_drafts_with_fs(&fs, &drafts, workspace).map_err(rq_err)?;
    let by_path: HashMap<&str, _> = drafts.iter().map(|(path, _)| *path).zip(results).collect();
    serde_json::to_string(&by_path).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn suppression_edit(
    source: &str,
    rule: &str,
    line: usize,
    column: usize,
    scope: &str,
) -> Result<String, JsError> {
    let scope: rq_lib::lint::SuppressionScope =
        serde_json::from_value(serde_json::Value::String(scope.to_string()))
            .map_err(|e| JsError::new(&format!("Invalid suppression scope: {e}")))?;
    let edit = rq_lib::lint::suppression_edit(source, rule, line, column, scope);
    serde_json::to_string(&edit).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn unused_suppression_removal(
    source: &str,
    line: usize,
    column: usize,
) -> Result<String, JsError> {
    let edit = rq_lib::lint::unused_suppression_removal(source, line, column);
    serde_json::to_string(&edit).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn check(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    env: Option<String>,
    source_root: Option<String>,
) -> Result<String, JsError> {
    let errors = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .check_path_in(
        Path::new(source),
        Path::new(source_root.as_deref().unwrap_or(source)),
        env.as_deref(),
    )
    .map_err(rq_err)?;

    let check_errors: Vec<CheckError> = errors
        .into_iter()
        .filter_map(|e| {
            if let RqError::Syntax(se) = e {
                se.file_path.map(|f| CheckError {
                    file: f,
                    line: se.line,
                    column: se.column,
                    message: se.message,
                })
            } else {
                None
            }
        })
        .collect();

    let result = CheckResult {
        errors: check_errors,
    };
    serde_json::to_string(&result).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn get_request_details(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    env: Option<String>,
    interpolate: bool,
    skip_required_variables: bool,
    variables_json: Option<String>,
    scope_file: Option<String>,
) -> Result<String, JsError> {
    let variables = parse_variables(variables_json.as_deref())?;
    let (details, _) = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .get_request_details(
        RequestTarget::new(Path::new(source), name).in_file(scope_file.as_deref().map(Path::new)),
        env.as_deref(),
        interpolate,
        skip_required_variables,
        &variables,
    )?;

    let headers: HashMap<String, String> = details.headers.into_iter().collect();
    let auth = details.auth_name.map(|n| AuthRef {
        name: n,
        auth_type: details.auth_type.unwrap_or_default(),
    });

    let view = RequestDetailsJson {
        name: details.name,
        description: details.description,
        url: details.url,
        method: details.method,
        headers,
        body: details.body,
        timeout: details.timeout,
        auth,
        required_variables: details.required_variables,
        confirmation_required: details.confirmation_required,
        output: details.output,
        view: details.view,
        file: details.file,
        request_file: details.request_file,
        line: details.line,
        character: details.character,
    };
    serde_json::to_string(&view).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn prepare_request(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    env: Option<String>,
    variables_json: Option<String>,
    scope_file: Option<String>,
) -> Result<String, JsError> {
    let variables = parse_variables(variables_json.as_deref())?;
    let prepared = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .prepare_request(
        RequestTarget::new(Path::new(source), name).in_file(scope_file.as_deref().map(Path::new)),
        env.as_deref(),
        &variables,
    )
    .map_err(rq_err)?;
    let secret_values = prepared.secret_values();
    let timeout_ms = prepared
        .timeout
        .map(|timeout| u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX));
    let auth = prepared.auth.map(|auth| PreparedAuthJson {
        name: auth.config.name,
        auth_type: auth.config.auth_type.as_str().to_string(),
        fields: auth
            .config
            .fields
            .into_iter()
            .map(|(k, v)| (k, v.value))
            .collect(),
        file: rq_lib::paths::clean_path(&auth.config.file_path),
        line: auth.config.line,
        character: auth.config.character,
        token_required: auth.token_required,
    });
    let confirmation_required = prepared.confirmation_required;
    let agent_confirmation_required = prepared.agent_confirmation_required;
    let output = prepared.output;
    let view_target = prepared.view;
    let request = prepared.request;
    let view = PreparedRequestJson {
        name: request.name,
        method: request.method.as_str().to_string(),
        url: request.url,
        headers: request.headers,
        body: request.body,
        timeout_ms,
        auth,
        confirmation_required,
        agent_confirmation_required,
        secret_values,
        output,
        view: view_target,
    };
    serde_json::to_string(&view).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn check_overrides(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    env: Option<String>,
    variables_json: Option<String>,
    scope_file: Option<String>,
) -> Result<String, JsError> {
    let variables = parse_variables(variables_json.as_deref())?;
    let check = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .check_overrides(
        RequestTarget::new(Path::new(source), name).in_file(scope_file.as_deref().map(Path::new)),
        env.as_deref(),
        &variables,
    )
    .map_err(rq_err)?;
    serde_json::to_string(&check).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn get_auth_details(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    env: Option<String>,
    interpolate: bool,
) -> Result<String, JsError> {
    let (auth_name, auth_type, fields, file, line, character) = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .get_auth_details(Path::new(source), name, env.as_deref(), interpolate)?;

    let view = AuthDetailsJson {
        name: auth_name,
        auth_type,
        environment: env,
        fields,
        file,
        line,
        character,
    };
    serde_json::to_string(&view).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn get_environment(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
) -> Result<String, JsError> {
    let entry = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .get_environment(Path::new(source), name)
    .map_err(rq_err)?;
    serde_json::to_string(&entry).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn get_endpoint(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    scope_file: Option<String>,
) -> Result<String, JsError> {
    let entry = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .get_endpoint(
        Path::new(source),
        name,
        scope_file.as_deref().map(Path::new),
    )
    .map_err(rq_err)?;
    serde_json::to_string(&entry).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn get_variable(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    env: Option<String>,
    interpolate: bool,
    scope_file: Option<String>,
) -> Result<String, JsError> {
    let entry = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .get_variable(
        Path::new(source),
        name,
        env.as_deref(),
        interpolate,
        scope_file.as_deref().map(Path::new),
    )
    .map_err(rq_err)?;
    serde_json::to_string(&entry).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn get_required_variable(
    files_json: &str,
    source: &str,
    name: &str,
    scope_file: &str,
    line: usize,
    character: usize,
) -> Result<String, JsError> {
    let entry = make_client(
        parse_files(files_json)?,
        WasmSecretProvider::new(None, Vec::new()),
        source,
    )
    .get_required_variable(Path::new(scope_file), (line, character), name);
    serde_json::to_string(&entry).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn list_variable_refs(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    scope_file: Option<String>,
    line: Option<usize>,
    character: Option<usize>,
) -> Result<String, JsError> {
    let refs: Vec<ReferenceLocation> = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_variable_references(
        Path::new(source),
        name,
        scope_file.as_deref().map(Path::new),
        line.zip(character),
    )
    .map_err(rq_err)?;
    serde_json::to_string(&refs).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn list_endpoint_refs(
    files_json: &str,
    secrets_json: &str,
    source: &str,
    name: &str,
    scope_file: Option<String>,
) -> Result<String, JsError> {
    let refs: Vec<ReferenceLocation> = make_client(
        parse_files(files_json)?,
        parse_secrets(secrets_json),
        source,
    )
    .list_endpoint_references(
        Path::new(source),
        name,
        scope_file.as_deref().map(Path::new),
    )
    .map_err(rq_err)?;
    serde_json::to_string(&refs).map_err(|e| JsError::new(&e.to_string()))
}

#[wasm_bindgen]
pub fn set_debug_logging(enabled: bool) {
    Logger::init_with_sink(
        enabled,
        Box::new(|line| {
            if let Ok(mut lines) = DEBUG_LOG.lock() {
                lines.push(line.to_string());
            }
        }),
    );
}

#[wasm_bindgen]
pub fn take_debug_logs() -> String {
    DEBUG_LOG
        .lock()
        .map(|mut lines| std::mem::take(&mut *lines).join("\n"))
        .unwrap_or_default()
}

#[wasm_bindgen]
pub fn log_sent_request(
    method: &str,
    url: &str,
    headers_json: &str,
    body: Option<String>,
) -> Result<(), JsError> {
    let headers: Vec<(String, String)> = serde_json::from_str(headers_json)
        .map_err(|e| JsError::new(&format!("Invalid headers: {e}")))?;
    RqClient::log_sent_request(method, url, &headers, body.as_deref());
    Ok(())
}

#[wasm_bindgen]
pub fn log_received_response(
    status: u16,
    headers_json: &str,
    elapsed_ms: f64,
) -> Result<(), JsError> {
    let headers: HashMap<String, String> = serde_json::from_str(headers_json)
        .map_err(|e| JsError::new(&format!("Invalid headers: {e}")))?;
    RqClient::log_received_response(status, &headers, elapsed_ms.max(0.0) as u128);
    Ok(())
}

#[derive(Serialize)]
struct AuthFieldEntry {
    name: &'static str,
    required: bool,
}

#[derive(Serialize)]
struct AuthTypeFields {
    auth_type: String,
    fields: Vec<AuthFieldEntry>,
}

#[wasm_bindgen]
pub fn auth_fields() -> Result<String, JsError> {
    let types: Vec<AuthTypeFields> = rq_lib::syntax::auth::AuthType::all()
        .iter()
        .map(|auth_type| AuthTypeFields {
            auth_type: auth_type.as_str().to_string(),
            fields: auth_type
                .fields()
                .into_iter()
                .map(|(name, required)| AuthFieldEntry { name, required })
                .collect(),
        })
        .collect();
    serde_json::to_string(&types).map_err(|e| JsError::new(&e.to_string()))
}

#[derive(Serialize)]
struct BodyFileView {
    #[serde(flatten)]
    info: BodyFileInfo,
    binary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
}

#[derive(Serialize)]
struct RoutedBodyView {
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<BodyFileView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_skipped: Option<OutputSkipped>,
}

#[wasm_bindgen]
pub fn route_response_body(
    headers_json: &str,
    body: &[u8],
    request_name: &str,
    status: u16,
    output_json: Option<String>,
    download_dir: Option<String>,
) -> Result<String, JsError> {
    let headers: HashMap<String, String> = serde_json::from_str(headers_json)
        .map_err(|e| JsError::new(&format!("Invalid headers: {e}")))?;
    let output: Option<OutputTarget> = output_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| JsError::new(&format!("Invalid output: {e}")))?;
    let routed = ResponseBody::route(
        &headers,
        body.to_vec(),
        request_name,
        status,
        output.as_ref(),
    );
    let view = RoutedBodyView {
        file: body_file_view(routed.body, download_dir.as_deref()),
        output_skipped: routed.output_skipped,
    };
    serde_json::to_string(&view).map_err(|e| JsError::new(&e.to_string()))
}

fn body_file_view(body: ResponseBody, download_dir: Option<&str>) -> Option<BodyFileView> {
    match body {
        ResponseBody::Text(_) => None,
        ResponseBody::Binary(binary) => Some(BodyFileView {
            path: download_dir.map(|dir| {
                binary
                    .info
                    .download_path(Path::new(dir))
                    .to_string_lossy()
                    .into_owned()
            }),
            info: binary.info,
            binary: true,
        }),
        ResponseBody::Output(output) => Some(BodyFileView {
            path: Some(output.path.to_string_lossy().into_owned()),
            info: output.info,
            binary: output.binary,
        }),
    }
}

#[wasm_bindgen]
pub fn version() -> String {
    rq_lib::version::app_version().to_string()
}
