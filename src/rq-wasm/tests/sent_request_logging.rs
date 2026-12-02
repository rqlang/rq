use rq_wasm::bindings;

#[test]
fn sent_request_trace_masks_a_secret_header() -> Result<(), Box<dyn std::error::Error>> {
    bindings::set_debug_logging(true);
    let headers = r#"[["X-Api-Key", "abc123"], ["Accept", "*/*"]]"#;
    bindings::log_sent_request("GET", "https://api.example.com/users", headers, None)
        .map_err(|_| "log_sent_request failed")?;
    let target = bindings::take_debug_logs();
    assert!(
        target.contains("> X-Api-Key: ***") && !target.contains("abc123"),
        "{target}"
    );
    Ok(())
}
