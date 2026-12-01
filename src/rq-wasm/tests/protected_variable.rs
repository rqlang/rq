use rq_wasm::bindings;
use serde_json::Value;

const PROTECTED: &str = r#"{"/workspace/api.rq": "protected let base_url = \"http://localhost:8080\";\n\nrq get(\"{{base_url}}/get\");\n"}"#;

const SECRET: &str = r#"{"os_vars": [["RQ__BASE_URL", "http://localhost:9999"]]}"#;

fn check_errors(files: &str, secrets: &str) -> Value {
    bindings::check(files, secrets, "/workspace/api.rq", None, None)
        .ok()
        .and_then(|output| serde_json::from_str::<Value>(&output).ok())
        .map(|result| result["errors"].clone())
        .unwrap_or(Value::Null)
}

#[test]
fn check_reports_a_secret_that_sets_a_protected_variable_at_its_declaration() {
    let target = &check_errors(PROTECTED, SECRET)[0];
    assert_eq!(
        (&target["line"], &target["column"], &target["message"]),
        (
            &Value::from(1),
            &Value::from(15),
            &Value::from("Variable 'base_url' is protected and cannot be set by a secret (.env file or RQ__ environment variable)")
        )
    );
}
