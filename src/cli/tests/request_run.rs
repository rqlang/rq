// Integration tests for rq CLI
use libtest_mimic::{run, Arguments, Failed, Trial};
use std::fs;
use std::path::{Path, PathBuf};

mod common;
use common::{rq_cmd, validate_json_response};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn main() {
    let args = Arguments::from_args();

    let mut trials: Vec<Trial> = vec![
        // Fixture tests (Manual setup)
        Trial::test("request_secrets_env_vars", test_request_secrets),
        Trial::test(
            "request_run_rejects_runtime_override_of_protected_variable",
            test_request_run_rejects_runtime_override_of_protected_variable,
        ),
        Trial::test(
            "request_run_rejects_secret_for_protected_variable",
            test_request_run_rejects_secret_for_protected_variable,
        ),
        Trial::test(
            "request_json_output_ends_with_newline",
            test_request_json_output_ends_with_newline,
        ),
        Trial::test(
            "request_text_output_starts_with_status",
            test_request_text_output_starts_with_status,
        ),
        Trial::test(
            "request_print_headers_omits_meta_and_body",
            test_request_print_headers_omits_meta_and_body,
        ),
        Trial::test(
            "request_print_body_omits_meta",
            test_request_print_body_omits_meta,
        ),
        Trial::test(
            "request_print_body_is_the_raw_body",
            test_request_print_body_is_the_raw_body,
        ),
        Trial::test(
            "request_print_filters_json_fields",
            test_request_print_filters_json_fields,
        ),
        Trial::test(
            "request_json_default_prints_meta_and_body",
            test_request_json_default_prints_meta_and_body,
        ),
        Trial::test(
            "request_print_rejects_unknown_part",
            test_request_print_rejects_unknown_part,
        ),
        Trial::test(
            "request_yes_sends_a_request_marked_confirm",
            test_request_yes_sends_a_request_marked_confirm,
        ),
        Trial::test(
            "request_debug_logs_masked_request_and_response",
            test_request_debug_logs_masked_request_and_response,
        ),
        Trial::test(
            "request_debug_header_masks_cli_variables",
            test_request_debug_header_masks_cli_variables,
        ),
        Trial::test(
            "request_debug_footer_reports_exit_code",
            test_request_debug_footer_reports_exit_code,
        ),
        Trial::test(
            "request_debug_traces_secret_and_variable_sources",
            test_request_debug_traces_secret_and_variable_sources,
        ),
        Trial::test(
            "request_secrets_uppercase_prefixes",
            test_request_secrets_uppercase_prefixes,
        ),
        Trial::test(
            "request_auth_token_backdoor",
            test_request_auth_token_backdoor,
        ),
        Trial::test(
            "request_auth_token_backdoor_upper",
            test_request_auth_token_backdoor_upper,
        ),
        Trial::test(
            "request_cli_variable_override",
            test_request_cli_variable_override,
        ),
        Trial::test("request_dotenv_file", test_request_dotenv),
        Trial::test(
            "request_run_without_name_lists_requests",
            test_request_run_without_name_lists_requests,
        ),
        Trial::test(
            "request_run_without_name_reports_source_without_requests",
            test_request_run_without_name_reports_source_without_requests,
        ),
        Trial::test(
            "request_run_without_name_lists_at_most_ten_requests",
            test_request_run_without_name_lists_at_most_ten_requests,
        ),
        Trial::test(
            "request_run_without_name_reports_syntax_error_of_file",
            test_request_run_without_name_reports_syntax_error_of_file,
        ),
        Trial::test(
            "request_run_without_name_warns_about_broken_directory_file",
            test_request_run_without_name_warns_about_broken_directory_file,
        ),
        Trial::test(
            "request_run_directory_runs_request_past_broken_file",
            test_request_run_directory_runs_request_past_broken_file,
        ),
        Trial::test(
            "request_run_directory_warns_about_broken_file_when_request_fails",
            test_request_run_directory_warns_about_broken_file_when_request_fails,
        ),
        Trial::test(
            "request_run_directory_reports_parse_error_when_request_is_missing",
            test_request_run_directory_reports_parse_error_when_request_is_missing,
        ),
        Trial::test(
            "request_debug_names_file_of_request",
            test_request_debug_names_file_of_request,
        ),
        Trial::test(
            "request_run_without_name_lists_each_directory_name_once",
            test_request_run_without_name_lists_each_directory_name_once,
        ),
        Trial::test(
            "request_run_file_not_found",
            test_request_run_file_not_found,
        ),
        Trial::test(
            "request_run_invalid_request_name",
            test_request_run_invalid_request_name,
        ),
        Trial::test(
            "request_run_invalid_variable_format",
            test_request_run_invalid_variable_format,
        ),
        Trial::test(
            "request_run_invalid_variable_name",
            test_request_run_invalid_variable_name,
        ),
        Trial::test(
            "request_run_ep_dot_notation",
            test_request_run_ep_dot_notation,
        ),
        Trial::test(
            "request_run_connection_refused",
            test_request_run_connection_refused,
        ),
        Trial::test(
            "request_required_variable_satisfied_by_cli",
            test_request_required_variable_satisfied_by_cli,
        ),
        Trial::test(
            "request_read_file_body_sends_no_content_type",
            test_read_file_body_sends_no_content_type,
        ),
        Trial::test(
            "request_read_json_body_sends_json_content_type",
            test_read_json_body_sends_json_content_type,
        ),
        Trial::test(
            "request_run_prints_lint_summary",
            test_request_run_prints_lint_summary,
        ),
        Trial::test(
            "request_run_json_lint_summary_uses_warning_key",
            test_request_run_json_lint_summary_uses_warning_key,
        ),
        Trial::test(
            "request_run_no_lint_skips_lint_summary",
            test_request_run_no_lint_skips_lint_summary,
        ),
        Trial::test(
            "request_run_lint_summary_quotes_source_with_spaces",
            test_request_run_lint_summary_quotes_source_with_spaces,
        ),
        Trial::test(
            "request_run_file_lint_ignores_sibling_files",
            test_request_run_file_lint_ignores_sibling_files,
        ),
        #[cfg(unix)]
        Trial::test(
            "request_run_terminates_on_symlink_loop",
            test_request_run_terminates_on_symlink_loop,
        ),
        Trial::test(
            "request_run_saves_an_unlabelled_binary_body",
            test_request_run_saves_an_unlabelled_binary_body,
        ),
        Trial::test(
            "request_run_json_reports_the_saved_binary_body",
            test_request_run_json_reports_the_saved_binary_body,
        ),
        Trial::test(
            "request_run_reports_a_binary_body_it_could_not_save",
            test_request_run_reports_a_binary_body_it_could_not_save,
        ),
        Trial::test(
            "request_run_names_the_saved_body_after_content_disposition",
            test_request_run_names_the_saved_body_after_content_disposition,
        ),
        Trial::test(
            "request_run_writes_a_text_body_to_the_request_output",
            test_request_run_writes_a_text_body_to_the_request_output,
        ),
        Trial::test(
            "request_run_json_reports_the_request_output_file",
            test_request_run_json_reports_the_request_output_file,
        ),
        Trial::test(
            "request_run_writes_a_binary_body_to_the_endpoint_folder",
            test_request_run_writes_a_binary_body_to_the_endpoint_folder,
        ),
        Trial::test(
            "request_run_prints_a_text_body_despite_the_endpoint_folder",
            test_request_run_prints_a_text_body_despite_the_endpoint_folder,
        ),
        Trial::test(
            "request_run_does_not_write_an_error_response_to_the_output",
            test_request_run_does_not_write_an_error_response_to_the_output,
        ),
        Trial::test(
            "request_run_does_not_write_outside_the_source_folder",
            test_request_run_does_not_write_outside_the_source_folder,
        ),
        Trial::test(
            "request_run_output_flag_writes_the_body_relative_to_the_current_directory",
            test_request_run_output_flag_writes_the_body_relative_to_the_current_directory,
        ),
        Trial::test(
            "request_run_output_flag_overwrites_an_existing_file",
            test_request_run_output_flag_overwrites_an_existing_file,
        ),
        Trial::test(
            "request_run_output_flag_replaces_the_output_attribute",
            test_request_run_output_flag_replaces_the_output_attribute,
        ),
        Trial::test(
            "request_run_output_flag_ending_with_a_separator_is_a_folder",
            test_request_run_output_flag_ending_with_a_separator_is_a_folder,
        ),
        Trial::test(
            "request_run_output_flag_json_reports_the_body_file",
            test_request_run_output_flag_json_reports_the_body_file,
        ),
        Trial::test(
            "request_run_output_flag_does_not_write_an_error_response",
            test_request_run_output_flag_does_not_write_an_error_response,
        ),
        Trial::test(
            "request_run_output_flag_that_cannot_be_written_exits_with_4",
            test_request_run_output_flag_that_cannot_be_written_exits_with_4,
        ),
    ];

    // Discover tests from organized directories
    let discovered_tests = discover_directory_tests();
    trials.extend(discovered_tests);

    run(&args, trials).exit();
}

// --- Fixture Tests ---

const LINT_WARNING_FIXTURE: &str = "tests/request/run/fixtures/lint_warning/users.rq";

fn run_lint_warning_fixture(extra: &[&str]) -> Result<std::process::Output, Failed> {
    rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            LINT_WARNING_FIXTURE,
            "-n",
            "missing",
        ])
        .args(extra)
        .output()
        .map_err(|e| format!("Failed to execute: {e}").into())
}

fn test_request_run_prints_lint_summary() -> Result<(), Failed> {
    let output = run_lint_warning_fixture(&[])?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let expected = format!(
        "Warning: 1 lint warning found, run `rq check -s {LINT_WARNING_FIXTURE}` for details\n\
         Error: Request not found: missing\n"
    );
    if stderr != expected || output.status.code() != Some(5) {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

fn test_request_run_json_lint_summary_uses_warning_key() -> Result<(), Failed> {
    let output = run_lint_warning_fixture(&["-f", "json"])?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let first_line = stderr.lines().next().unwrap_or("");
    let warning: serde_json::Value = serde_json::from_str(first_line)
        .map_err(|e| format!("stderr is not valid JSON: {e}\n{stderr}"))?;
    let message = warning["warning"]["message"].as_str().unwrap_or("");
    if !message.starts_with("1 lint warning found") {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

fn test_request_run_no_lint_skips_lint_summary() -> Result<(), Failed> {
    let output = run_lint_warning_fixture(&["--no-lint"])?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr != "Error: Request not found: missing\n" {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

fn test_request_run_lint_summary_quotes_source_with_spaces() -> Result<(), Failed> {
    let dir = std::env::temp_dir().join(format!("rq lint quoted {}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let source = dir.join("my users.rq");
    std::fs::copy(LINT_WARNING_FIXTURE, &source)
        .map_err(|e| format!("Failed to copy fixture: {e}"))?;
    let output = rq_cmd()
        .args(["request", "run", "-s"])
        .arg(&source)
        .args(["-n", "missing"])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"));
    std::fs::remove_dir_all(&dir).ok();
    let output = output?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let expected = format!("run `rq check -s \"{}\"` for details", source.display());
    if !stderr.contains(&expected) {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

fn test_request_run_file_lint_ignores_sibling_files() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            "tests/request/run/fixtures/lint_scope/get.rq",
            "-n",
            "missing",
        ])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr != "Error: Request not found: missing\n" {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

#[cfg(unix)]
fn test_request_run_terminates_on_symlink_loop() -> Result<(), Failed> {
    let root = common::symlink_loop_dir("rq_run_symlink_loop")?;
    let mut cmd = rq_cmd();
    cmd.args(["request", "run", "-s"])
        .arg(root.join("sub"))
        .args(["-n", "missing"]);
    let output = common::output_within(cmd, std::time::Duration::from_secs(20));
    std::fs::remove_dir_all(&root).ok();
    let output = output?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.code() != Some(5)
        || !stderr.starts_with("Warning: 1 lint warning found")
        || !stderr.contains("Request 'missing' not found")
    {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

fn test_request_json_output_ends_with_newline() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            "tests/request/run/input/basic.rq",
            "-n",
            "basic",
            "-f",
            "json",
        ])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.ends_with("}\n") {
        return Err(format!("Expected trailing newline, got: {stdout:?}").into());
    }
    Ok(())
}

fn test_request_text_output_starts_with_status() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            "tests/request/run/input/basic.rq",
            "-n",
            "basic",
        ])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines();
    let request_line = lines.next().unwrap_or_default();
    let status_line = lines.next().unwrap_or_default();
    if request_line != "basic  GET http://localhost:8080/get"
        || !status_line.starts_with("200 OK · ")
        || !status_line.ends_with(" ms")
    {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn run_basic_with(extra: &[&str]) -> Result<std::process::Output, Failed> {
    rq_cmd()
        .args([
            "request",
            "run",
            "--no-lint",
            "-s",
            "tests/request/run/input/basic.rq",
            "-n",
            "basic",
        ])
        .args(extra)
        .output()
        .map_err(|e| format!("Failed to execute: {e}").into())
}

const BINARY_BODY: &[u8] = &[0x89, b'P', b'N', b'G', 0x00, 0xff, 0xfe, b'\n'];

fn temp_dir_for(name: &str) -> Result<PathBuf, Failed> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("temp")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn run_against_binary_response(
    name: &str,
    response: ResponseTemplate,
    extra: &[&str],
    temp_dir: &Path,
) -> Result<std::process::Output, Failed> {
    let runtime = tokio::runtime::Runtime::new()?;
    let server = runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(response)
            .mount(&server)
            .await;
        server
    });
    let rq_path = format!("{}/{name}.rq", env!("CARGO_TARGET_TMPDIR"));
    fs::write(&rq_path, format!("rq {name}(\"{}/file\");\n", server.uri()))?;
    let output = rq_cmd()
        .args(["request", "run", "--no-lint", "-s", &rq_path, "-n", name])
        .args(extra)
        .env("TMPDIR", temp_dir)
        .env("TMP", temp_dir)
        .env("TEMP", temp_dir)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(output)
}

fn saved_path_in_text(output: &std::process::Output) -> Result<String, Failed> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .find_map(|line| line.split_once(" saved to "))
        .map(|(_, path)| path.to_string())
        .ok_or_else(|| format!("No saved body in output: {stdout}").into())
}

fn test_request_run_saves_an_unlabelled_binary_body() -> Result<(), Failed> {
    let temp_dir = temp_dir_for("unlabelled_binary")?;
    let output = run_against_binary_response(
        "unlabelled_binary",
        ResponseTemplate::new(200).set_body_bytes(BINARY_BODY),
        &["-p", "b"],
        &temp_dir,
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let path = saved_path_in_text(&output)?;
    if !stdout.starts_with(&format!("binary body ({} bytes)", BINARY_BODY.len()))
        || !Path::new(&path).starts_with(&temp_dir)
        || !path.ends_with("unlabelled_binary.bin")
        || fs::read(&path)? != BINARY_BODY
    {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn test_request_run_json_reports_the_saved_binary_body() -> Result<(), Failed> {
    let temp_dir = temp_dir_for("json_binary")?;
    let output = run_against_binary_response(
        "json_binary",
        ResponseTemplate::new(200).set_body_raw(BINARY_BODY, "image/png"),
        &["-f", "json"],
        &temp_dir,
    )?;
    let result = parse_first_result(&output)?;
    let body_file = &result["body_file"];
    let path = body_file["path"].as_str().ok_or("Missing body_file.path")?;
    if result.get("body").is_some()
        || body_file["media_type"] != "image/png"
        || body_file["size"] != BINARY_BODY.len()
        || body_file["binary"] != true
        || !path.ends_with("json_binary.png")
        || fs::read(path)? != BINARY_BODY
    {
        return Err(format!("Unexpected result: {result}").into());
    }
    Ok(())
}

fn test_request_run_names_the_saved_body_after_content_disposition() -> Result<(), Failed> {
    let temp_dir = temp_dir_for("disposition_binary")?;
    let output = run_against_binary_response(
        "disposition_binary",
        ResponseTemplate::new(200)
            .set_body_raw(BINARY_BODY, "application/octet-stream")
            .insert_header(
                "content-disposition",
                "attachment; filename=\"../report.pdf\"",
            ),
        &["-p", "b"],
        &temp_dir,
    )?;
    let path = saved_path_in_text(&output)?;
    let saved = Path::new(&path);
    if saved.file_name().and_then(|name| name.to_str()) != Some("report.pdf")
        || fs::read(saved)? != BINARY_BODY
    {
        return Err(format!("Unexpected path: {path}").into());
    }
    Ok(())
}

fn test_request_run_reports_a_binary_body_it_could_not_save() -> Result<(), Failed> {
    let temp_dir = temp_dir_for("unsaved_binary")?;
    let not_a_directory = temp_dir.join("file");
    fs::write(&not_a_directory, "")?;
    let output = run_against_binary_response(
        "unsaved_binary",
        ResponseTemplate::new(200).set_body_raw(BINARY_BODY, "image/png"),
        &["-p", "mb"],
        &not_a_directory,
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.contains("200")
        || !stdout.contains(&format!(
            "binary body (image/png, {} bytes) could not be saved: ",
            BINARY_BODY.len()
        ))
    {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

const JSON_BODY: &str = "{\"users\":[]}";

fn run_with_output(
    name: &str,
    rq_source: impl Fn(&str) -> String,
    response: ResponseTemplate,
    extra: &[&str],
) -> Result<(std::process::Output, PathBuf), Failed> {
    let (output, source) = run_in_source(name, rq_source, response, extra)?;
    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok((output, source))
}

fn run_in_source(
    name: &str,
    rq_source: impl Fn(&str) -> String,
    response: ResponseTemplate,
    extra: &[&str],
) -> Result<(std::process::Output, PathBuf), Failed> {
    let runtime = tokio::runtime::Runtime::new()?;
    let server = runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(response)
            .mount(&server)
            .await;
        server
    });
    let source = temp_dir_for(name)?.join("api");
    fs::create_dir_all(&source)?;
    let source = fs::canonicalize(source)?;
    fs::write(source.join("api.rq"), rq_source(&server.uri()))?;
    let output = rq_cmd()
        .args(["request", "run", "--no-lint", "-s"])
        .arg(&source)
        .args(extra)
        .current_dir(&source)
        .output()?;
    Ok((output, source))
}

fn users_request(uri: &str) -> String {
    format!("rq users(\"{uri}/users\");\n")
}

fn test_request_run_output_flag_writes_the_body_relative_to_the_current_directory(
) -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_flag_text",
        users_request,
        json_response(200),
        &["-n", "users", "-p", "b", "-o", "out/users.json"],
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!(
        "body (application/json, {} bytes) saved to {}\n",
        JSON_BODY.len(),
        Path::new("out").join("users.json").display()
    );
    if stdout != expected || fs::read_to_string(source.join("out").join("users.json"))? != JSON_BODY
    {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn test_request_run_output_flag_overwrites_an_existing_file() -> Result<(), Failed> {
    let target = temp_dir_for("output_flag_existing")?.join("users.json");
    fs::write(&target, "old")?;
    let path = target.display().to_string();
    run_with_output(
        "output_flag_overwrite",
        users_request,
        json_response(200),
        &["-n", "users", "-o", &path],
    )?;
    if fs::read_to_string(&target)? != JSON_BODY {
        return Err("The existing file was not overwritten".into());
    }
    Ok(())
}

fn test_request_run_output_flag_replaces_the_output_attribute() -> Result<(), Failed> {
    let (_, source) = run_with_output(
        "output_flag_attribute",
        |uri| format!("[output(\"attribute/\")]\nrq users(\"{uri}/users\");\n"),
        json_response(200),
        &["-n", "users", "-o", "chosen.json"],
    )?;
    if !source.join("chosen.json").exists() || source.join("attribute").exists() {
        return Err("The output attribute was not replaced".into());
    }
    Ok(())
}

fn test_request_run_output_flag_ending_with_a_separator_is_a_folder() -> Result<(), Failed> {
    let (_, source) = run_with_output(
        "output_flag_folder",
        users_request,
        json_response(200),
        &["-n", "users", "-o", "downloads/"],
    )?;
    if fs::read_to_string(source.join("downloads").join("users.json"))? != JSON_BODY {
        return Err("The body was not written into the folder".into());
    }
    Ok(())
}

fn test_request_run_output_flag_json_reports_the_body_file() -> Result<(), Failed> {
    let (output, _) = run_with_output(
        "output_flag_json",
        users_request,
        json_response(200),
        &["-n", "users", "-f", "json", "-o", "users.json"],
    )?;
    let result = parse_first_result(&output)?;
    if result.get("body").is_some()
        || result["body_file"]["path"] != "users.json"
        || result["body_file"]["binary"] != false
    {
        return Err(format!("Unexpected result: {result}").into());
    }
    Ok(())
}

fn test_request_run_output_flag_does_not_write_an_error_response() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_flag_error_status",
        users_request,
        json_response(404),
        &["-n", "users", "-p", "b", "-o", "users.json"],
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let warning = "Warning: Body not written to users.json: the response status is 404\n";
    if stdout != format!("{JSON_BODY}\n") || stderr != warning || source.join("users.json").exists()
    {
        return Err(format!("Unexpected output: {stdout}{stderr}").into());
    }
    Ok(())
}

fn test_request_run_output_flag_that_cannot_be_written_exits_with_4() -> Result<(), Failed> {
    let blocker = temp_dir_for("output_flag_blocker")?.join("blocker");
    fs::write(&blocker, "")?;
    let path = blocker.join("users.json").display().to_string();
    let (output, _) = run_in_source(
        "output_flag_unwritable",
        users_request,
        json_response(200),
        &["-n", "users", "-p", "b", "-o", &path],
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.code() != Some(4)
        || stdout != format!("{JSON_BODY}\n")
        || !stderr.starts_with(&format!("Error: Body not written to {path}: "))
        || stderr.contains("Warning")
    {
        return Err(format!("Unexpected output: {stdout}{stderr}").into());
    }
    Ok(())
}

fn json_response(status: u16) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_raw(JSON_BODY, "application/json")
}

fn test_request_run_writes_a_text_body_to_the_request_output() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_text",
        |uri| format!("[output(\"out/users.json\")]\nrq users(\"{uri}/users\");\n"),
        json_response(200),
        &["-n", "users", "-p", "b"],
    )?;
    let file = source.join("out").join("users.json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!(
        "body (application/json, {} bytes) saved to {}\n",
        JSON_BODY.len(),
        file.display()
    );
    if stdout != expected || fs::read_to_string(&file)? != JSON_BODY {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn test_request_run_json_reports_the_request_output_file() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_json",
        |uri| format!("[output(\"out/\")]\nrq users(\"{uri}/users\");\n"),
        json_response(200),
        &["-n", "users", "-f", "json"],
    )?;
    let result = parse_first_result(&output)?;
    let file = source.join("out").join("users.json");
    if result.get("body").is_some()
        || result["body_file"]["path"] != file.display().to_string()
        || result["body_file"]["media_type"] != "application/json"
        || result["body_file"]["binary"] != false
    {
        return Err(format!("Unexpected result: {result}").into());
    }
    Ok(())
}

fn test_request_run_writes_a_binary_body_to_the_endpoint_folder() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_endpoint_binary",
        |uri| {
            format!("[output(\"downloads/\")]\nep files(\"{uri}\") {{\n  rq logo(\"/logo\");\n}}\n")
        },
        ResponseTemplate::new(200).set_body_raw(BINARY_BODY, "image/png"),
        &["-n", "files.logo", "-p", "b"],
    )?;
    let file = source.join("downloads").join("files.logo.png");
    if !String::from_utf8_lossy(&output.stdout).starts_with("binary body (image/png")
        || saved_path_in_text(&output)? != file.display().to_string()
        || fs::read(&file)? != BINARY_BODY
    {
        return Err(format!(
            "Unexpected output: {}",
            String::from_utf8_lossy(&output.stdout)
        )
        .into());
    }
    Ok(())
}

fn test_request_run_prints_a_text_body_despite_the_endpoint_folder() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_endpoint_text",
        |uri| {
            format!("[output(\"downloads/\")]\nep api(\"{uri}\") {{\n  rq users(\"/users\");\n}}\n")
        },
        json_response(200),
        &["-n", "api.users", "-p", "b"],
    )?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if stdout != format!("{JSON_BODY}\n") || source.join("downloads").exists() {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn test_request_run_does_not_write_an_error_response_to_the_output() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_error_status",
        |uri| format!("[output(\"users.json\")]\nrq users(\"{uri}/users\");\n"),
        json_response(404),
        &["-n", "users", "-p", "b"],
    )?;
    let file = source.join("users.json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let warning = format!(
        "Warning: Body not written to {}: the response status is 404\n",
        file.display()
    );
    if stdout != format!("{JSON_BODY}\n") || stderr != warning || file.exists() {
        return Err(format!("Unexpected output: {stdout}{stderr}").into());
    }
    Ok(())
}

fn test_request_run_does_not_write_outside_the_source_folder() -> Result<(), Failed> {
    let (output, source) = run_with_output(
        "output_outside",
        |uri| format!("[output(\"../users.json\")]\nrq users(\"{uri}/users\");\n"),
        json_response(200),
        &["-n", "users", "-p", "b"],
    )?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let outside = source.parent().ok_or("parent")?.join("users.json");
    if !stderr.contains("is outside the source folder") || outside.exists() {
        return Err(format!("Unexpected output: {stderr}").into());
    }
    Ok(())
}

fn test_request_yes_sends_a_request_marked_confirm() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "--no-lint",
            "-s",
            "tests/request/run/input/confirm/marked__code_9__.rq",
            "-n",
            "purge",
            "--yes",
        ])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !stdout.contains("200") {
        return Err(format!(
            "Unexpected output: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

fn test_request_print_headers_omits_meta_and_body() -> Result<(), Failed> {
    let output = run_basic_with(&["-p", "h"])?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success()
        || !stdout.contains("content-type: application/json")
        || stdout.contains("200 OK")
        || stdout.contains('{')
    {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn test_request_print_body_omits_meta() -> Result<(), Failed> {
    let output = run_basic_with(&["-p", "b"])?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !stdout.starts_with('{') || stdout.contains("200 OK") {
        return Err(format!("Unexpected output: {stdout}").into());
    }
    Ok(())
}

fn test_request_print_body_is_the_raw_body() -> Result<(), Failed> {
    let text = run_basic_with(&["-p", "b"])?;
    let json = run_basic_with(&["-p", "b", "-f", "json"])?;
    let raw_body = parse_first_result(&json)?["body"]
        .as_str()
        .ok_or("Missing body in json output")?
        .to_string();
    let stdout = String::from_utf8_lossy(&text.stdout);
    if stdout.strip_suffix('\n') != Some(raw_body.as_str()) {
        return Err(format!("Expected the raw body {raw_body:?}, got {stdout:?}").into());
    }
    Ok(())
}

fn parse_first_result(output: &std::process::Output) -> Result<serde_json::Value, Failed> {
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("Invalid JSON output: {e}"))?;
    Ok(envelope["results"][0].clone())
}

fn test_request_print_filters_json_fields() -> Result<(), Failed> {
    let output = run_basic_with(&["-p", "h", "-f", "json"])?;
    let result = parse_first_result(&output)?;
    if !result["request_name"].is_null()
        || !result["response_headers"].is_object()
        || !result["status"].is_null()
        || !result["body"].is_null()
        || !result["request_headers"].is_null()
    {
        return Err(format!("Unexpected result: {result}").into());
    }
    Ok(())
}

fn test_request_json_default_prints_meta_and_body() -> Result<(), Failed> {
    let output = run_basic_with(&["-f", "json"])?;
    let result = parse_first_result(&output)?;
    if result["request_name"] != "basic"
        || result["status"] != 200
        || !result["body"].is_string()
        || !result["response_headers"].is_null()
        || !result["request_headers"].is_null()
    {
        return Err(format!("Unexpected result: {result}").into());
    }
    Ok(())
}

fn test_request_print_rejects_unknown_part() -> Result<(), Failed> {
    let output = run_basic_with(&["-p", "mx"])?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() || !stderr.contains("Invalid part 'x', expected any of m, h, b") {
        return Err(format!("Unexpected stderr: {stderr}").into());
    }
    Ok(())
}

fn test_request_debug_logs_masked_request_and_response() -> Result<(), Failed> {
    let dir = std::env::temp_dir().join(format!("rq_test_debug_log_{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let file = dir.join("debug.rq");
    fs::write(
        &file,
        "rq get(\"http://localhost:8080/get\", $[\n    \"Authorization\": \"Bearer s3cr3t\"\n]);\n",
    )
    .map_err(|e| format!("Failed to write temp file: {e}"))?;
    let output = rq_cmd()
        .args(["request", "run", "-d", "-n", "get", "-s"])
        .arg(&file)
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.contains("> GET http://localhost:8080/get\n")
        || !stderr.contains("> Authorization: ***\n")
        || !stderr.contains("< 200 OK (")
        || stderr.contains("s3cr3t")
    {
        return Err(format!("Unexpected debug output: {stderr}").into());
    }
    Ok(())
}

fn debug_stderr(args: &[&str]) -> Result<String, Failed> {
    let output = rq_cmd()
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stderr).to_string())
}

fn test_request_debug_header_masks_cli_variables() -> Result<(), Failed> {
    let stderr = debug_stderr(&[
        "request",
        "run",
        "-d",
        "-s",
        "tests/request/run/input/basic.rq",
        "-n",
        "basic",
        "-v",
        "token=s3cr3t",
    ])?;
    if !stderr.contains("* rq ")
        || !stderr.contains("-v token=***")
        || !stderr.contains("* Working directory: ")
        || stderr.contains("s3cr3t")
    {
        return Err(format!("Unexpected debug header: {stderr}").into());
    }
    Ok(())
}

fn test_request_debug_footer_reports_exit_code() -> Result<(), Failed> {
    let stderr = debug_stderr(&[
        "request",
        "run",
        "-d",
        "-s",
        "tests/request/run/input/basic.rq",
        "-n",
        "basic",
        "-e",
        "missing",
    ])?;
    if !stderr.contains("* Finished with exit code 3: Environment not found: missing") {
        return Err(format!("Unexpected debug footer: {stderr}").into());
    }
    Ok(())
}

fn test_request_debug_traces_secret_and_variable_sources() -> Result<(), Failed> {
    let stderr = debug_stderr(&[
        "request",
        "run",
        "-d",
        "-s",
        "tests/request/run/input/environments__env_local__.rq",
        "-n",
        "env_local_demo",
        "-e",
        "local",
    ])?;
    if !stderr.contains("* Secrets from tests/request/run/input/.env: env_secret")
        || !stderr.contains("* Variable base_url from env:local")
        || stderr.contains("secret_from_env_file")
    {
        return Err(format!("Unexpected debug trace: {stderr}").into());
    }
    Ok(())
}

fn run_protected_fixture(
    extra_args: &[&str],
    env: Option<(&str, &str)>,
) -> Result<std::process::Output, Failed> {
    let mut command = rq_cmd();
    command.args([
        "request",
        "run",
        "-s",
        "tests/request/run/fixtures/protected/protected.rq",
        "-n",
        "get",
    ]);
    command.args(extra_args);
    if let Some((key, value)) = env {
        command.env(key, value);
    }
    command
        .output()
        .map_err(|e| Failed::from(format!("Failed to execute command: {e}")))
}

fn expect_protected_rejection(output: std::process::Output, cause: &str) -> Result<(), Failed> {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let expected = format!("Variable 'base_url' is protected and cannot be {cause}");
    if output.status.code() != Some(3) || !stderr.contains(&expected) {
        return Err(format!(
            "Expected exit 3 with '{expected}', got {:?}: {stderr}",
            output.status.code()
        )
        .into());
    }
    Ok(())
}

fn test_request_run_rejects_runtime_override_of_protected_variable() -> Result<(), Failed> {
    let output = run_protected_fixture(&["-v", "base_url=http://localhost:9999"], None)?;
    expect_protected_rejection(output, "overridden at run time")
}

fn test_request_run_rejects_secret_for_protected_variable() -> Result<(), Failed> {
    let output = run_protected_fixture(&[], Some(("RQ__BASE_URL", "http://localhost:9999")))?;
    expect_protected_rejection(
        output,
        "set by a secret (.env file or RQ__ environment variable)",
    )
}

fn test_request_secrets() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-f",
            "json",
            "-s",
            "tests/request/run/fixtures/secrets/secrets.rq",
            "-n",
            "secrets_demo",
            "--environment",
            "local",
        ])
        .env("rq__os_token", "from_env_specific_os")
        .env("rq__secret_value", "from_env_specific_dot_env")
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_json_response(
        &stdout,
        Path::new("tests/request/run/fixtures/secrets/secrets.json"),
    )
    .map_err(Failed::from)
}

fn test_request_secrets_uppercase_prefixes() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-f",
            "json",
            "-s",
            "tests/request/run/fixtures/secrets_uppercase_prefixes/test.rq",
            "-n",
            "prefix_test",
            "--environment",
            "local",
        ])
        .env("RQ__ENV__LOCAL__VAR_FROM_OS", "val_os")
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_json_response(
        &stdout,
        Path::new("tests/request/run/fixtures/secrets_uppercase_prefixes/test.json"),
    )
    .map_err(Failed::from)
}

fn test_request_auth_token_backdoor() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-f",
            "json",
            "-s",
            "tests/request/run/fixtures/auth_token_backdoor/test.rq",
            "-n",
            "backdoor_test",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_json_response(
        &stdout,
        Path::new("tests/request/run/fixtures/auth_token_backdoor/test.json"),
    )
    .map_err(Failed::from)
}

fn test_request_auth_token_backdoor_upper() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-f",
            "json",
            "-s",
            "tests/request/run/fixtures/auth_token_backdoor_upper/test.rq",
            "-n",
            "backdoor_test",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_json_response(
        &stdout,
        Path::new("tests/request/run/fixtures/auth_token_backdoor_upper/test.json"),
    )
    .map_err(Failed::from)
}

fn test_request_cli_variable_override() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-f",
            "json",
            "-s",
            "tests/request/run/fixtures/cli_override/override.rq",
            "-n",
            "cli_variable_override",
            "-v",
            "color=red",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_json_response(
        &stdout,
        Path::new("tests/request/run/fixtures/cli_override/override.json"),
    )
    .map_err(Failed::from)
}

fn test_request_dotenv() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-f",
            "json",
            "-s",
            "tests/request/run/fixtures/dotenv/dotenv.rq",
            "-n",
            "dotenv_test",
            "--environment",
            "local",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_json_response(
        &stdout,
        Path::new("tests/request/run/fixtures/dotenv/dotenv.json"),
    )
    .map_err(Failed::from)
}

fn run_without_name(source: &str) -> Result<(i32, String), Failed> {
    let output = rq_cmd()
        .args(["request", "run", "--no-lint", "-s", source])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Ok((output.status.code().unwrap_or(-1), stderr))
}

fn test_request_run_without_name_lists_requests() -> Result<(), Failed> {
    let target = run_without_name("tests/request/run/input/named_parameters.rq")?;
    let expected = "Error: --name is required. Requests in tests/request/run/input/named_parameters.rq: mixed_params, named_endpoint.child_named, named_endpoint.child_request, named_params_request, named_partial";
    if target != (1, expected.to_string()) {
        return Err(format!("Unexpected result: {target:?}").into());
    }
    Ok(())
}

fn test_request_run_without_name_reports_source_without_requests() -> Result<(), Failed> {
    let target = run_without_name("tests/request/run/input/foo.rq")?;
    let expected = "Error: --name is required, but tests/request/run/input/foo.rq has no requests";
    if target != (1, expected.to_string()) {
        return Err(format!("Unexpected result: {target:?}").into());
    }
    Ok(())
}

fn test_request_run_without_name_lists_at_most_ten_requests() -> Result<(), Failed> {
    let dir = std::env::temp_dir().join(format!("rq_test_many_names_{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
    let file = dir.join("many.rq");
    let requests: String = (1..=12)
        .map(|i| format!("rq r{i:02}(\"http://localhost/{i}\");\n\n"))
        .collect();
    fs::write(&file, requests).map_err(|e| format!("Failed to write temp file: {e}"))?;
    let source = file.to_string_lossy().to_string();
    let target = run_without_name(&source);
    fs::remove_dir_all(&dir).ok();
    let expected = format!(
        "Error: --name is required. Requests in {source}: r01, r02, r03, r04, r05, r06, r07, r08, r09, r10 and 2 more, run `rq request list -s {source}` to see them all"
    );
    if target? != (1, expected.clone()) {
        return Err(format!("Expected: {expected}").into());
    }
    Ok(())
}

const BROKEN_SIBLING: &str = "tests/request/run/fixtures/broken_sibling";

fn test_request_run_without_name_reports_syntax_error_of_file() -> Result<(), Failed> {
    let target = run_without_name(&format!("{BROKEN_SIBLING}/a_broken.rq"))?;
    let expected = format!(
        "Error: Syntax error in {BROKEN_SIBLING}/a_broken.rq at line 1, column 11: Expected ')'"
    );
    if target != (2, expected) {
        return Err(format!("Unexpected result: {target:?}").into());
    }
    Ok(())
}

fn test_request_run_without_name_warns_about_broken_directory_file() -> Result<(), Failed> {
    let target = run_without_name(BROKEN_SIBLING)?;
    let expected = format!(
        "Warning: Syntax error in {BROKEN_SIBLING}/a_broken.rq at line 1, column 11: Expected ')'\nError: --name is required. Requests in {BROKEN_SIBLING}: list, unreachable"
    );
    if target != (1, expected) {
        return Err(format!("Unexpected result: {target:?}").into());
    }
    Ok(())
}

fn run_in_broken_sibling(name: &str) -> Result<(i32, String, String), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "--no-lint",
            "-p",
            "m",
            "-s",
            BROKEN_SIBLING,
            "-n",
            name,
        ])
        .output()
        .map_err(|e| format!("Failed to execute: {e}"))?;
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).trim().to_string(),
    ))
}

fn test_request_run_directory_runs_request_past_broken_file() -> Result<(), Failed> {
    let (code, stdout, stderr) = run_in_broken_sibling("list")?;
    let warning = format!(
        "Warning: Syntax error in {BROKEN_SIBLING}/a_broken.rq at line 1, column 11: Expected ')'"
    );
    if code != 0 || !stdout.starts_with("list  GET http://localhost:8080/get") || stderr != warning
    {
        return Err(format!("Unexpected result: {code} {stdout} {stderr}").into());
    }
    Ok(())
}

fn test_request_run_directory_warns_about_broken_file_when_request_fails() -> Result<(), Failed> {
    let (code, _, stderr) = run_in_broken_sibling("unreachable")?;
    let warning = format!(
        "Warning: Syntax error in {BROKEN_SIBLING}/a_broken.rq at line 1, column 11: Expected ')'\n"
    );
    if code == 0 || !stderr.starts_with(&warning) {
        return Err(format!("Unexpected result: {code} {stderr}").into());
    }
    Ok(())
}

fn test_request_run_directory_reports_parse_error_when_request_is_missing() -> Result<(), Failed> {
    let (code, _, stderr) = run_in_broken_sibling("missing")?;
    let expected = format!(
        "Error: Syntax error in {BROKEN_SIBLING}/a_broken.rq at line 1, column 11: Expected ')'"
    );
    if (code, stderr.as_str()) != (2, expected.as_str()) {
        return Err(format!("Unexpected result: {code} {stderr}").into());
    }
    Ok(())
}

fn test_request_debug_names_file_of_request() -> Result<(), Failed> {
    let stderr = debug_stderr(&[
        "request",
        "run",
        "-d",
        "--no-lint",
        "-s",
        "tests/request/run/input/endpoint",
        "-n",
        "e1.get",
    ])?;
    if !stderr.contains("* Request 'e1/get' from ")
        || !stderr.contains("endpoint/endpoint_variables.rq\n")
    {
        return Err(format!("Unexpected debug trace: {stderr}").into());
    }
    Ok(())
}

fn test_request_run_without_name_lists_each_directory_name_once() -> Result<(), Failed> {
    let (_, target) = run_without_name("tests/request/run/input/endpoint")?;
    if target.matches("test.get").count() != 1 {
        return Err(format!("Unexpected result: {target}").into());
    }
    Ok(())
}

fn test_request_run_file_not_found() -> Result<(), Failed> {
    let output = rq_cmd()
        .args(["request", "run", "-s", "non_existent_file"])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if output.status.code() != Some(2) {
        return Err(format!("Expected exit code 2, got: {:?}", output.status.code()).into());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.contains("Path does not exist") {
        return Err(
            format!("Expected error message about path not existing, got: {stderr}").into(),
        );
    }

    Ok(())
}

fn test_request_run_invalid_request_name() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-n",
            "invalid-name!",
            "-s",
            "tests/request/run/input",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if output.status.code() != Some(2) {
        return Err(format!("Expected exit code 2, got: {:?}", output.status.code()).into());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.contains("Name must match pattern") {
        return Err(format!("Expected error message about invalid pattern, got: {stderr}").into());
    }

    Ok(())
}

fn test_request_run_invalid_variable_format() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-v",
            "invalid_format",
            "-s",
            "tests/request/run/input",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if output.status.code() != Some(2) {
        return Err(format!("Expected exit code 2, got: {:?}", output.status.code()).into());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.contains("Variable must be in format NAME=VALUE") {
        return Err(format!("Expected error message about variable format, got: {stderr}").into());
    }

    Ok(())
}

fn test_request_run_invalid_variable_name() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-v",
            "1invalid=value",
            "-s",
            "tests/request/run/input",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if output.status.code() != Some(2) {
        return Err(format!("Expected exit code 2, got: {:?}", output.status.code()).into());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.contains("Invalid variable name") {
        return Err(
            format!("Expected error message about invalid variable name, got: {stderr}").into(),
        );
    }

    Ok(())
}

fn sent_content_type(source: &str) -> Result<Option<String>, Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-d",
            "--no-lint",
            "-n",
            "post",
            "-s",
            source,
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!("Request failed: {stderr}").into());
    }

    Ok(stderr
        .lines()
        .filter_map(|line| line.split_once("] > content-type: "))
        .map(|(_, value)| value.to_string())
        .next())
}

fn test_read_file_body_sends_no_content_type() -> Result<(), Failed> {
    let target = sent_content_type("tests/request/run/input/sys_func/read_file_json_body.rq")?;

    if let Some(content_type) = target {
        return Err(format!(
            "io.read_file() returns a string, so its body must not derive a content type, got {content_type}"
        )
        .into());
    }

    Ok(())
}

fn test_read_json_body_sends_json_content_type() -> Result<(), Failed> {
    let target = sent_content_type("tests/request/run/input/sys_func/read_json_body__code_0__.rq")?;

    match target.as_deref() {
        Some("application/json") => Ok(()),
        other => {
            Err(format!("io.read_json() body must derive application/json, got {other:?}").into())
        }
    }
}

fn test_request_run_ep_dot_notation() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            "tests/request/run/input/endpoint.rq",
            "-n",
            "api.get",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if output.status.code() == Some(2) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Validation rejected dot notation name: {stderr}").into());
    }
    if output.status.code() == Some(5) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Request 'api.get' was not found (dot notation not normalized): {stderr}"
        )
        .into());
    }

    Ok(())
}

fn test_request_run_connection_refused() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            "tests/request/run/fixtures/connection_refused/test.rq",
            "-n",
            "get",
            "-f",
            "json",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if output.status.success() {
        return Err("Expected command to fail but it succeeded".into());
    }

    if output.status.code() != Some(6) {
        return Err(format!("Expected exit code 6, got: {:?}", output.status.code()).into());
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let parsed: serde_json::Value = serde_json::from_str(stderr.trim())
        .map_err(|e| format!("stderr is not valid JSON: {e}\nstderr: {stderr}"))?;

    let error = parsed
        .get("error")
        .ok_or("Missing 'error' key in JSON output")?;

    if error.get("type").and_then(|t| t.as_str()) != Some("network") {
        return Err(format!(
            "Expected error.type 'network', got: {:?}",
            error.get("type")
        )
        .into());
    }

    let message = error
        .get("message")
        .and_then(|m| m.as_str())
        .ok_or("Missing error.message in JSON output")?;

    if !message.contains("Connection refused") && !message.contains("connection refused") {
        return Err(format!(
            "Expected error message to contain 'Connection refused', got: {message}"
        )
        .into());
    }

    Ok(())
}

fn test_request_required_variable_satisfied_by_cli() -> Result<(), Failed> {
    let output = rq_cmd()
        .args([
            "request",
            "run",
            "-s",
            "tests/request/run/input/required/missing__code_3__.rq",
            "-n",
            "get_user",
            "-v",
            "user_id=42",
        ])
        .output()
        .map_err(|e| format!("Failed to execute command: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Expected success when required variable is supplied via CLI, got: {stderr}"
        )
        .into());
    }

    Ok(())
}

// --- Directory Test Discovery ---

fn discover_directory_tests() -> Vec<Trial> {
    let mut trials = Vec::new();

    // Request Run Tests
    trials.extend(discover_tests_in_root(Path::new("tests/request/run/input")));

    trials
}

fn discover_tests_in_root(root_dir: &Path) -> Vec<Trial> {
    let mut trials = Vec::new();
    collect_tests(root_dir, Path::new(""), &mut trials);
    trials
}

fn collect_tests(base_dir: &Path, relative_dir: &Path, trials: &mut Vec<Trial>) {
    let current_dir = base_dir.join(relative_dir);
    if let Ok(entries) = fs::read_dir(&current_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().unwrap();
                let new_relative = relative_dir.join(dir_name);
                collect_tests(base_dir, &new_relative, trials);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rq") {
                let file_stem = path.file_stem().unwrap().to_string_lossy().to_string();
                let dir_str = relative_dir.to_string_lossy().to_string();

                let test_name = if dir_str.is_empty() {
                    file_stem.clone()
                } else {
                    // Replace path separators with underscores for the test name
                    let safe_dir = dir_str.replace(std::path::MAIN_SEPARATOR, "_");
                    format!("{safe_dir}_{file_stem}")
                };

                let dir_name_owned = dir_str;
                let file_stem_owned = file_stem;

                trials.push(Trial::test(test_name, move || {
                    run_directory_test(&dir_name_owned, &file_stem_owned)
                }));
            }
        }
    }
}

fn run_directory_test(dir_name: &str, file_name: &str) -> Result<(), Failed> {
    let (input_file, expected_file, expected_json) = if dir_name.is_empty() {
        (
            format!("tests/request/run/input/{file_name}.rq"),
            format!("tests/request/run/expected/{file_name}.txt"),
            format!("tests/request/run/expected/{file_name}.json"),
        )
    } else {
        (
            format!("tests/request/run/input/{dir_name}/{file_name}.rq"),
            format!("tests/request/run/expected/{dir_name}/{file_name}.txt"),
            format!("tests/request/run/expected/{dir_name}/{file_name}.json"),
        )
    };

    let expected_code =
        extract_exit_code_from_name(dir_name).or_else(|| extract_exit_code_from_name(file_name));
    let env_name = extract_env_from_name(file_name);
    let request_name = extract_request_from_name(file_name);
    let use_dir_source = file_name.contains("__dir__");

    let source = if use_dir_source {
        Path::new(&input_file)
            .parent()
            .unwrap()
            .to_string_lossy()
            .to_string()
    } else {
        input_file.clone()
    };
    let has_expectation = Path::new(&expected_json).exists()
        || Path::new(&expected_file).exists()
        || expected_code.is_some();
    let request_names = match request_name {
        Some(name) => vec![name],
        None => listed_request_names(&source).unwrap_or_else(|| vec![UNLISTED_REQUEST.to_string()]),
    };
    if request_names.is_empty() {
        if has_expectation {
            return Err("`request list` found no requests to run".into());
        }
        println!("⚠️  Skipping {dir_name}_{file_name}: companion file without requests");
        return Ok(());
    }
    let json_output = Path::new(&expected_json).exists();

    let mut stdouts = Vec::new();
    let mut outputs = Vec::new();
    let mut output = None;
    for name in &request_names {
        let mut cmd = rq_cmd();
        cmd.args([
            "request",
            "run",
            "--source",
            &source,
            "--no-lint",
            "--name",
            name,
        ]);
        if let Some(ref env) = env_name {
            cmd.args(["--environment", env]);
        }
        if json_output {
            cmd.args(["-f", "json"]);
        }
        let run = cmd
            .output()
            .map_err(|e| format!("Failed to execute command: {e}"))?;
        let stdout = String::from_utf8_lossy(&run.stdout).to_string();
        let stderr = String::from_utf8_lossy(&run.stderr).to_string();
        outputs.push(if stderr.is_empty() {
            stdout.clone()
        } else {
            stderr.clone()
        });
        stdouts.push(stdout);
        let failed = !run.status.success();
        output = Some((run, stderr));
        if failed {
            break;
        }
    }
    let (output, stderr) = output.ok_or("No request to run")?;

    let stdout = merge_results(&stdouts);
    let actual_output = outputs
        .iter()
        .map(|output| output.trim())
        .collect::<Vec<_>>()
        .join("\n");

    if let Some(code) = expected_code {
        let actual_code = output.status.code().unwrap_or(-1);
        if actual_code != code {
            return Err(
                format!("Exit code mismatch! Expected: {code}, Actual: {actual_code}").into(),
            );
        }
        println!("✅ Exit code matches expected: {code}");
    }

    let expected_json_path = Path::new(&expected_json);
    if expected_json_path.exists() {
        if !output.status.success() {
            return Err(format!("Command failed: {stderr}").into());
        }
        validate_json_response(&stdout, expected_json_path).map_err(Failed::from)?;
    } else {
        let expected_path = Path::new(&expected_file);
        if expected_path.exists() {
            let expected_content = fs::read_to_string(expected_path)
                .map_err(|e| format!("Failed to read expected file {expected_file}: {e}"))?;

            let actual_trimmed = actual_output.trim();
            let expected_trimmed = expected_content.trim();

            if actual_trimmed != expected_trimmed {
                return Err(format!(
                    "Output mismatch!\nExpected:\n{expected_trimmed}\n\nActual:\n{actual_trimmed}"
                )
                .into());
            }
            println!("✅ Text output matches expected");
        } else {
            // If no expected file and no exit code check, skip
            if expected_code.is_none() {
                println!("⚠️  Skipping test {dir_name}_{file_name}: No expected file found");
                return Ok(());
            }
        }
    }

    Ok(())
}

const UNLISTED_REQUEST: &str = "unlisted_request";

fn listed_request_names(source: &str) -> Option<Vec<String>> {
    let output = rq_cmd()
        .args(["request", "list", "-s", source, "-f", "json"])
        .output()
        .ok()?;
    let listed: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).ok()?;
    let names: Vec<String> = listed
        .iter()
        .filter_map(|request| request["name"].as_str())
        .map(|name| name.replace('/', "."))
        .collect();
    Some(names)
}

fn merge_results(stdouts: &[String]) -> String {
    let results: Vec<serde_json::Value> = stdouts
        .iter()
        .filter_map(|stdout| serde_json::from_str::<serde_json::Value>(stdout).ok())
        .filter_map(|envelope| envelope["results"].as_array().cloned())
        .flatten()
        .collect();
    serde_json::json!({ "results": results }).to_string()
}

fn extract_exit_code_from_name(test_name: &str) -> Option<i32> {
    if let Some(pos) = test_name.find("__code_") {
        let after = &test_name[pos + 7..];
        if let Some(end) = after.find("__") {
            if let Ok(code) = after[..end].parse::<i32>() {
                return Some(code);
            }
        }
    }
    None
}

fn extract_env_from_name(test_name: &str) -> Option<String> {
    if let Some(pos) = test_name.find("__env_") {
        let after = &test_name[pos + 6..];
        if let Some(end) = after.find("__") {
            return Some(after[..end].to_string());
        }
        return Some(after.to_string());
    }
    None
}

fn extract_request_from_name(test_name: &str) -> Option<String> {
    if let Some(pos) = test_name.find("__req_") {
        let after = &test_name[pos + 6..];
        if let Some(end) = after.find("__") {
            return Some(after[..end].to_string());
        }
        return Some(after.to_string());
    }
    None
}
