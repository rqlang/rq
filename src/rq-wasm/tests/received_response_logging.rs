use rq_wasm::bindings;

#[test]
fn received_response_trace_masks_a_cookie() -> Result<(), Box<dyn std::error::Error>> {
    bindings::set_debug_logging(true);
    let headers = r#"{"set-cookie": "session=abc123", "content-type": "application/json"}"#;
    bindings::log_received_response(200, headers, 12.0)
        .map_err(|_| "log_received_response failed")?;
    let target = bindings::take_debug_logs();
    assert!(
        target.contains("< set-cookie: ***") && !target.contains("abc123"),
        "{target}"
    );
    Ok(())
}
