# RQ Project — Claude Instructions

## What is rq

`rq` is an open-source tool for managing and executing HTTP requests.

**Core invariant**: syntax layer is strictly separate from execution layer. Parse once, reuse results. Never mix HTTP logic into parser code.

**Shared code across channels**: the CLI, the VS Code extension and the MCP server must share as much code as possible. Architecture, design and implementation put behaviour in `rq-lib` (reached by the extension and the MCP server through `rq-wasm`) and keep each channel a thin adapter, so a fix lands once and is tested once. Never re-implement in one channel something another already does (file discovery, path resolution, skip lists, validation); move it into the shared layer instead.

---

## Repository Structure

```
rq/
├── Cargo.toml              # Workspace: members = ["src/cli", "src/rq-lib"]
├── src/
│   ├── cli/                # Thin CLI binary — commands only, no business logic
│   │   ├── src/
│   │   │   ├── main.rs
│   │   │   └── commands/   # auth, check, env, ep, request, shared, var
│   │   └── tests/          # Integration + unit tests
│   ├── rq-lib/             # Core library — all parsing + HTTP execution
│   │   └── src/
│   │       ├── syntax/     # Syntax layer: tokenizer, parser, AST
│   │       ├── client/     # HTTP execution layer
│   │       ├── auth/       # Auth providers (bearer, oauth2, etc.)
│   │       └── native/     # Platform-specific implementations
│   └── rq-wasm/            # WASM build of rq-lib (not in workspace)
├── src/vscode-extension/   # TypeScript VSCode extension
├── tests/uat/              # UAT / integration tests
├── docs/
└── deployment/
```

The VSCode extension talks to `rq-wasm` in-process (worker), not a CLI subprocess — it does not re-implement parsing.

---

## Where things live

**Core library — `src/rq-lib/src/`**
- `syntax/` — tokenizer, parser, AST, semantic analysis
  - `tokenizer.rs`, `token.rs`, `keywords.rs`, `reader.rs` — lexing
  - `parsers/` — per-construct: `request.rs`, `endpoint.rs`, `environment.rs`, `variable.rs`, `import.rs`, `attributes.rs`, `auth.rs`
  - `rq_file.rs` — top-level parsed-file model
  - `resolve.rs` — cross-file symbol/reference resolution
  - `analysis.rs` — semantic validation (powers `check`)
  - `variable_context.rs` — variable precedence/scoping; `VariableContext::for_file` is the single place that turns a parsed `RqFile` (imports already merged), its environment and secrets into a `VariableContext`
  - `auth/` — auth config AST (bearer, oauth2 variants)
  - `functions/` — built-ins, grouped by category (`datetime/`, `io/`, `random/`, `sys/`)
  - `secrets.rs`, `fs.rs` — syntax-side hooks into platform traits
- `client/` — request execution (`mod.rs`, `models.rs`). `RqClient::prepare_request` turns a request into exactly what is sent (resolution, auth, default headers, timeout) and is the only place that does; `run` is `prepare` + token acquisition + `HttpClient::execute`
- `auth/` — runtime auth providers: `bearer.rs`, `oauth2_*.rs`, `auth_provider.rs`. Each `AuthProvider` has `known_token` (apply a token that needs no network call; defaults to the `auth_token` variable) and `configure` (obtain one that is not known yet)
- `native/` — native (non-WASM) impls of `fs`, `http`, `secrets`; `NativeFs` builds without the `native` feature so `rq-wasm` can test against the disk
- `paths.rs` — `walk_rq_files`, the only directory walk every channel uses (hidden directories and `.rqignore` entries skipped, 50,000-entry limit)
- `http.rs` (`HttpClient` trait, `request_timeout`), `error.rs`, `logger.rs`, `version.rs`, `lib.rs`

**CLI — `src/cli/src/`**
- `main.rs` — entry point, arg dispatch
- `commands/` — one file per top-level command: `auth.rs`, `check.rs`, `env.rs`, `ep.rs`, `request.rs`, `var.rs`, plus `shared.rs`, `validators.rs`
- `core/` — CLI-only helpers: `formatter.rs`, `exit_code.rs`, `error.rs`, `logger.rs`, `version.rs`

**WASM bindings — `src/rq-wasm/src/`**
- `bindings.rs` — JS-facing API surface (add here when exposing new `rq-lib` calls)
- `fs.rs` — `WasmFs`: the unsaved drafts the caller passes, over the disk read through Node's `fs` (`NativeFs` in host tests). Callers send only drafts, never the workspace
- `http.rs`, `secrets.rs` — WASM impls of `native/` traits
- `wasm/` — built artifacts; do not edit

**VSCode extension — `src/vscode-extension/src/`**
- `extension.ts` — activation
- `wasmHost.ts`, `wasmWorker.ts` — runs `rq-wasm` in a worker
- `rqClient.ts` — typed wrapper over `wasmCall`; all extension code talks to rq through here
- `commands/` — one file per palette command (`runRequest.ts`, `selectEnvironment.ts`, `openEndpoint.ts`, …)
- `language/` — LSP-style providers: `completionProvider.ts`, `diagnosticsProvider.ts`, `hoverProvider.ts`, `definitionProvider.ts`, `referenceProvider.ts`, `renameProvider.ts`, `formattingProvider.ts`, `signatureHelpProvider.ts`
- `auth/` — OAuth flows in TS (PKCE, implicit, refresh, callback handlers)
- `requestExplorer.ts`, `configurationExplorer.ts` — tree views
- `ui/webviewGenerator.ts` — webview HTML

## Where to add new features

| Change | Where |
|---|---|
| New syntax / keyword | `rq-lib/src/syntax/keywords.rs` + matching `parsers/*.rs` + AST node |
| Variable lookup or interpolation for a new command or binding | Start from `RqClient::file_context` (backed by `VariableContext::for_file`) and add the endpoint, request and CLI scopes; extend `for_file` if it lacks something, never assemble variables in the caller |
| New semantic check / diagnostic | `rq-lib/src/syntax/analysis.rs` |
| New built-in function | `rq-lib/src/syntax/functions/<category>/` + register in `functions/mod.rs` |
| New auth provider | Field validation in `syntax/auth/` (no execution there), runtime `AuthProvider` in `auth/` (`known_token` + `configure`) registered in `auth::get_provider` |
| Anything that changes what a request sends (URL, headers, body, auth, timeout) | `RqClient::prepare` in `rq-lib/src/client/mod.rs`; never in `rqClient.ts` |
| New CLI command | `cli/src/commands/<name>.rs` + dispatch in `main.rs` |
| New JS-callable API | `rq-wasm/src/bindings.rs` + matching method in `vscode-extension/src/rqClient.ts` |
| New VSCode command | `vscode-extension/src/commands/<name>.ts` + register in `extension.ts` + `package.json` |
| New LSP feature | `vscode-extension/src/language/<feature>Provider.ts` |

---

## Commands

All Rust commands run from the **workspace root** (`/Users/javito/_code/rq`).

After **any** Rust change, run in this order:
```bash
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

`src/rq-wasm/` is **not** a workspace member, so the commands above skip it entirely. After touching `rq-wasm/src/` — or any `rq-lib` signature that `bindings.rs` calls — run its own pass from that directory, which is what `wasm_bvt.yaml` checks in CI:
```bash
cd src/rq-wasm
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo check --target wasm32-unknown-unknown
```

Specific test runs:
```bash
cargo test --test request_run        # integration tests
cargo test <test_name>               # single test
cargo build --release
```

VSCode extension (`src/vscode-extension/`):
```bash
npm install && npm run compile
npm run watch   # during development
npm run test
npm run build-wasm   # after changing rq-wasm or rq-lib; compile only copies the built artifacts
```

---

## Rust Code Style

- Method ordering within `impl` blocks: constructors → public methods (grouped) → private methods (grouped). Private helpers always go at the bottom, after all public methods.
- **No comments (`//`, `///`)** — names must be self-explanatory
- Methods ≤ ~50 lines; extract helpers for complex logic
- No `.unwrap()` in production; use `?`
- Public APIs: `Result<T, Box<dyn std::error::Error>>` with descriptive messages
- Imports: `std` → external crates → internal modules; import types directly

---

## TypeScript Code Style

- **No comments, JSDoc, or docstrings**
- `camelCase` functions/variables; `PascalCase` classes/interfaces/types/enums
- `const` over `let`; never `var`; `async/await` over Promises

---

## Testing

- Test instance named `target`
- Each test covers exactly one behavior

### Test layout (`src/cli/tests/`)

```
tests/
├── common/mod.rs           # rq_cmd(), json_subset(), validate_json_response()
├── fixtures/               # Certs, auth templates, shared .rq files
├── request/run/
│   ├── input/              # .rq input files (auto-discovered)
│   └── expected/           # .json or .txt expected output (mirrors input structure)
├── request_run.rs          # Integration harness (libtest-mimic, harness=false)
├── request_list.rs         # request list command
├── request_show.rs
├── auth_show.rs / auth_list.rs / auth_integration_providers.rs
├── env_list.rs / ep_list.rs / ep_show.rs / ep_refs.rs
├── var_show.rs / var_list.rs / var_refs.rs
├── check.rs
└── help.rs
```

### Check tests — `check/run` pattern

Auto-discovered from `tests/check/input/`. Each `.rq` → one test. Expected output in `tests/check/expected/` at the same relative path. Files with no matching expected `.json` are treated as fixtures/companion imports and skipped.

**Filename suffixes:**

| Suffix | Meaning |
|---|---|
| `__env_NAME__` | Pass `-e NAME` to the check command |
| `__dir__` | Run check on the parent directory (file is an empty sentinel) |

**Expected output:**
- Always `.json` — subset-checked via `json_subset` (`{{*}}` wildcard, `{{regex:...}}`)
- Exit code inferred from expected: empty `errors` → exit 0, non-empty → exit 1

**To add a check test:**
1. `tests/check/input/{name}{__opts__}.rq`
2. `tests/check/expected/{name}{__opts__}.json`
3. `cargo test --test check_run`

**For directory-level check tests:**
1. Add empty sentinel `tests/check/input/{dir}/__dir__.rq`
2. Add `tests/check/expected/{dir}/__dir__.json`

**Two tests stay manual in `check_run.rs`** (can't be expressed as files):
- `check_nonexistent_source` — non-existent path
- `check_endpoint_shared_url_var_deduped` — inline temp file

---

### Integration tests — `request/run` pattern

Auto-discovered from `tests/request/run/input/`. Each `.rq` → one test. Expected output in `tests/request/run/expected/` at the same relative path.

**Filename suffixes:**

| Suffix | Meaning |
|---|---|
| `__code_N__` | Expect exit code N (default 0) |
| `__env_NAME__` | Use environment NAME |
| `__req_NAME__` | Run request NAME (dot notation for ep requests: `ep.req`). Without it, the harness runs each request `request list` reports for the source, one `-n` at a time in that (alphabetical) order, and merges their bodies; a source without requests is a companion fixture and is skipped |
| `__dir__` | Use directory source |

**Expected output:**
- `.json` — JSON subset validation (`{{*}}` wildcard, `{{regex:...}}`)
- `.txt` — Exact stderr/stdout match (error cases)
- Both present → `.json` takes precedence

**To add an integration test:**
1. `tests/request/run/input/{feature}/{name}{__opts__}.rq`
2. `tests/request/run/expected/{feature}/{name}{__opts__}.json` (or `.txt`)
3. `cargo test --test request_run`

### Unit tests

Add `#[test]` to the existing `tests/{command}.rs`. Create a new file only for a brand-new command.

```rust
mod common;
use common::rq_cmd;

#[test]
fn test_request_list_text() -> Result<(), Box<dyn std::error::Error>> {
    let output = rq_cmd()
        .args(["request", "list", "-s", "tests/request/run/input/basic.rq"])
        .output()?;
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)?.contains("expected_value"));
    Ok(())
}
```

### Manual fixture tests (env vars / special dirs)

Add directly to `request_run.rs` using `Command::new(env!("CARGO_BIN_EXE_rq"))`.

### Test helpers (`common/mod.rs`)

| Helper | Use |
|---|---|
| `rq_cmd()` | `Command` → binary via `env!("CARGO_BIN_EXE_rq")` |
| `json_subset(expected, actual)` | Subset assertion with `{{*}}` / `{{regex:...}}` |
| `validate_json_response(stdout, path)` | Parse response envelope, validate body against `.json` |
| `validate_pure_json_response(stdout, path)` | Raw JSON output vs `.json` file |

### When CLI output changes

1. Output format changed → update matching `.json`/`.txt` expected files
2. New flag → add input `.rq` + expected file pair
3. New error → add `__code_N__` test with `.txt` expected
4. Always run: `cargo test --test request_run && cargo test`

---

## Git branches

- Every issue is worked on its own branch, linked to the issue: `gh issue develop <n> --name features/<n> --base main --checkout`
- Name: `features/<issue-number>` with nothing after the number, e.g. `features/307`

## Git commits

- Subject line only, imperative, sentence case, no trailing period: `Type check endpoint parameters and header values`
- Short and descriptive: one line saying what changed. Add a body only when a decision needs explaining, never to list the files touched
- One commit per logical change — split unrelated work instead of bundling it
- **Never add `Co-Authored-By`, `Generated with`, or any other attribution line** to a commit or a pull request description

## Working on a Task

1. Identify affected crate(s): `src/rq-lib/` (core logic), `src/cli/` (commands/CLI), `src/vscode-extension/`
2. Read the specific files before modifying
3. **Always add tests** for every change — no exceptions. For new syntax errors or validation, add input/expected files following the check pattern (see below). For TypeScript logic, add a test in the matching `test/language/*.test.ts` file.
4. Run `cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && cargo test`

---

## Invariants every change must preserve

Check these whenever a change touches the language, and state which ones you verified when reviewing:

- **Spec conformance** — new syntax matches the rqlang reference (`rqlang-syntax` skill / `get_rq_reference`). The parser must not accept forms the reference does not define, and the reference is the source of truth over existing behaviour.
- **Error positions** — every diagnostic carries the line/column of the offending token, not of the construct or the file start. Multi-byte characters must not shift offsets.
- **Parser robustness** — empty input, truncated constructs and unterminated strings/blocks produce a diagnostic, never a panic and never an infinite loop.
- **Formatter idempotence** — `fmt(fmt(x)) == fmt(x)` for every input, valid or not.
- **Formatter content preservation** — formatting only changes whitespace outside string literals and comments: it never adds, drops or reorders tokens, and never edits the inside of a literal or of a comment. In a document that leaves a quote unterminated the literal boundaries are undefined, so only the weaker guarantee holds there: no token is added, dropped or reordered.
- **CLI ↔ extension parity** — a language-level feature is reachable from both surfaces: `rq-wasm/src/bindings.rs` plus the matching `rqClient.ts` method, not only the CLI.
- **No panics on user input** — no `.unwrap()`, `.expect()`, `panic!`, slicing or indexing on any path reachable from a `.rq` file, a CLI argument or an HTTP response.
- **Format-independent output** — every CLI command prints the same content whatever `-f/--format` says: `text` and `json` only change the representation, never which fields, sections or items appear, nor their defaults. A flag that filters the output (such as `-p/--print`) applies to every format alike.
- **Single execution pipeline** — the CLI and the extension send the same request for the same file: both go through `RqClient::prepare_request` (the extension via the `prepare_request` binding). Its `RequestTarget` keeps the two roles apart: `source` is the context the user chose — `-s/--source` in the CLI, the opened folder in the extension — and is where the `.env` comes from; `scope_file` only picks which file the request is loaded from. Never derive the `.env` from the request's file. The extension only does transport and token acquisition (interactive OAuth2, client credentials with a certificate); it never adds headers, parses timeouts or resolves auth fields itself, and feeds an acquired token back as `auth_token` so `rq-lib` applies it. `run_sends_exactly_the_prepared_request` guards the CLI side.
- **Variable precedence** — `variable_context.rs` resolution order stays unchanged unless the change is explicitly about precedence, and then it comes with a test per level. From lowest to highest: `let` → environment → secrets → endpoint → request → CLI `-v`. Imports are a textual merge (rqlang reference, Imports): the imported `let`s take the position of the `import` statement and the last definition wins, so a `let` after the `import` overrides the imported one and a `let` before it is overridden. A name declared with `protected let` is the exception: only that declaration and the `env` blocks give it a value, any other definition is an error whatever its position, and a secret, endpoint `let`, `[required]` or runtime value with that name fails the request before sending (`analysis::protection_errors` rejects a redefinition when `RqFile::from_content` loads the file, so every surface refuses it; `VariableContext::protection_error` rejects a secret or runtime value in `prepare`, and `check` reports a protected secret at the declaration). A change to resolution keeps that rejection in place and tests it per layer.
- **Single variable resolution path** — every surface that resolves a variable (`request run`, `request show`, variable show, auth details, `check`, and each `rq-wasm` binding) builds its context from the parsed `RqFile` through `RqClient::file_context`. No function in `client/`, `rq-wasm` or the extension collects files, imports, environments or secrets into a `VariableContext` by hand, and none re-walks imports to gather variables: the parser has already merged them. A change to resolution comes with a test that compares two surfaces, such as `run` against `get_request_details`, on the same input.

## What NOT to Do

- No comments in code
- No `.unwrap()` in production Rust
- No mixing of syntax/parsing logic with HTTP/execution logic
- Do not modify `deployment/` unless explicitly required
- Do not create new files without checking if logic fits in an existing module
