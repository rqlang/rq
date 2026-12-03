# VS Code extension UAT checklist

Manual checklist for every visual feature of the rq VS Code extension. Each case reads `Do → Check`. The [extension guide](../../docs/VSCODE_EXTENSION.md) describes the expected behaviour in full.

## Setup

- Open **this folder** (`tests/uat`) as the workspace, in an Extension Development Host (F5 from `src/vscode-extension`) or with the packaged `.vsix` installed.
- Echo server on `:8080`: `docker run -d --rm --name rq-echo -p 8080:80 ealen/echo-server` (stop: `docker stop rq-echo`).
- `cp .env.example .env` here, in `tests/uat`: secrets are read only from the opened folder. An older `auth/.env` is ignored; move it here and rename its `ENV__OAUTH_AC_DEFAULT_ENV__…` and `ENV__OAUTH_IMPLICIT_DEFAULT_ENV__…` keys to `…_VSCODE_ENV__…`.
- Internet access to `httpbin.org` (sections E and F).
- Keycloak on `:9090`, only for section G: `scripts/start-keycloak-uat.sh` (Windows: `.ps1`), user `uat` / password `uat`; stop with `scripts/stop-keycloak-uat.sh`.
- **Run** means the ▶ button next to the request in the **Requests** view; **env X** means picking `X` with the environment button in the view title (**None** unless stated).
- Expected errors in every section: all of `errors/` (broken on purpose) and, with env None, `Unresolved variable` in `auth/basic.rq` (`auth_name`) and `requests/basic.rq` (`base_url`).
- Revert scratch edits afterwards, from the repo root: `git checkout -- tests/uat && git clean -fd tests/uat`. It discards every uncommitted change under `tests/uat`.

| Folder | Used by |
|---|---|
| `errors/` | A — one error per file |
| `editor/` | B, C — navigation (`api.rq`, `orders.rq`, `invoices.rq`), `unformatted.rq`, `lint.rq` |
| `requests/` | B — empty `autocomplete.rq`, typed into |
| `requests/` | A, B, D, E, F — `basic.rq` with envs `local` / `alt` from `shared.rq`, `variables_env.rq`, `endpoints.rq`, `confirm.rq`, `protected.rq`, `responses.rq` + `views/` |
| `auth/` | G — one `env` per auth provider in `shared.rq`, requests in `basic.rq` |
| `ignored/` | D — skipped through `.rqignore` |

## A. Highlighting and diagnostics

- **A1** Open `requests/endpoints.rq` → keywords, attributes, strings, `{{...}}` interpolations and the `/* */` comment are colored distinctly.
- **A2** Open `errors/syntax_error.rq` → red squiggle at 2:22, Problems: `Expected ',' or ']'`, source `rq`.
- **A3** Open `errors/validation_error.rq` → error at `token_url` (2:5): `bearer auth 'invalid_bearer' has unexpected field 'token_url'. Expected fields: token`.
- **A4** Open `errors/missing_variable.rq` → `Unresolved variable: 'base_url'` at 1:14, on the `{{base_url}}` inside the URL.
- **A5** Open `errors/duplicate_name.rq` → error only on the second `get_users`.
- **A6** Open `errors/missing_view.rq` → error on the path: `View …/errors/views/missing.html not found`.
- **A7** Without opening it, check Problems → the `errors/` files are listed anyway (the whole folder is checked).
- **A8** In a new `scratch.rq` type `rq ping("http://localhost:8080/test");`, then delete the closing `"` → squiggle within ~1 s, unsaved.
- **A9** Restore the `"` → squiggle and Problems entry gone within ~1 s.
- **A10** Open `requests/basic.rq` with env None → `Unresolved variable: 'base_url'` on `shared_with_env`; select env `local` → the error clears.

## B. Editing

Autocomplete runs in order on the empty `requests/autocomplete.rq`; each step adds to the file. Trigger with Ctrl+Space / ⌃Space. Never save it (turn auto-save off): its `users`, `env local` and `my_auth` would show up in sections D and E. After B17, close it with **Don't Save**.

- **B1** Empty file, trigger → templates `rq …`, `ep …`, `ep crud`, `env …`, `auth bearer`, `auth oauth2_authorization_code`, `auth oauth2_client_credentials (cert_file)`, `auth oauth2_client_credentials (client_secret)`, `auth oauth2_implicit`, keywords `import`, `let`, `protected`. Every template except `auth bearer` shows an **Example:** in its docs. Inserted, URLs, scopes, the env value and the cert path are empty, names keep their placeholder (`rq_name`, `ep_name`, `my_auth`, `client_id`…), and `redirect_uri` is `http://localhost:8080/callback` in `auth oauth2_authorization_code` but empty in `auth oauth2_implicit`.
- **B2** Type `let base = ` and trigger → `random.guid()`, `datetime.now()`, `io.read_file()`, `io.read_json()`; no variables. Finish with `"http://localhost:8080";`.
- **B3** `let user_id = ` and trigger → `base` offered. Finish with `"123";`.
- **B4** Type `rq get_users("{{` → list opens on its own with `base` and `user_id`. Finish `rq get_users("{{base}}/users");`.
- **B5** `rq post_user(` and trigger → variables, functions and `url:`, `headers:`, `body:`. Pick `url:`, type `"{{base}}/users",`, Enter, trigger → only `headers:` and `body:` remain.
- **B6** Inside `headers: $["` trigger → header names (`Accept`, `Authorization`, `Content-Type`…); `"Con` filters to `Content-Length`, `Content-Type`; picking one inserts `"Content-Type": ""`.
- **B7** `let h = $[` / `let b = ${` and trigger → `$[` and `${` scaffolds with key and value tab stops.
- **B8** `ep api(` and trigger → `url:`, `headers:`, `qs:`. Finish `ep api(url: base, qs: "v=1");`.
- **B9** `ep users<` and trigger → `api` offered. Finish `ep users<api>("/users") {`; inside it trigger → `rq` and the `rq …` template.
- **B10** On a line inside the `ep`, type `[` and trigger → `method`, `timeout`, `auth`, `required`, `doc.description`, `confirm`, `output`, `ui.view`. `[` inside `$[...]` offers none of them.
- **B11** Pick `method` → `method(GET)` with a choice of every HTTP verb; pick `POST`.
- **B12** Above a new `env local {` type `[` and trigger → only `confirm` and `ui.color`; `ui.color` offers `red`, `orange`, `yellow`, `green`, `blue`, `purple`.
- **B13** `auth my_auth(` and trigger → `auth_type`, then `bearer`, `oauth2_authorization_code`, `oauth2_client_credentials`, `oauth2_implicit`. Finish `auth my_auth(auth_type.bearer) {`; inside trigger → `token:` first; after adding it, `token:` is gone.
- **B14** `[auth("` and trigger → `my_auth`.
- **B15** On line 1 type `import "` and trigger → the other `.rq` files of the workspace.
- **B16** Pick `ep crud` → `ep resources(…)` with `list`, `get`, `post`, `put`, `patch`, `delete`; typing the first tab stop renames every `resources` occurrence, including the `-post.json` / `-put.json` / `-patch.json` paths.
- **B17** Signature help: type `rq x(` → `rq x(url, headers?, body?)` with `url` bold; after `,` → `headers?` bold. Same for `ep x(` (`url, headers?, qs?`), `auth x(` (`auth_type`), `io.read_json(` (`path: string`) and `datetime.now(` (`format?: string`).
- **B18** Hover in `editor/orders.rq`: `ep orders` → endpoint summary and its description; `order_id` → value `42` and source; `import "api"` → the imported file; `[doc.description` → attribute docs. In `editor/invoices.rq`, `invoice_id` → *(required)*, value provided at runtime. In `requests/autocomplete.rq`, `random.guid()` → signature and description; `auth my_auth` → its type and fields; in `requests/confirm.rq`, `env production` → its variables.
- **B19** Go to definition (F12): `api` in `ep orders<api>` → `editor/api.rq`; `order_id` in `rq get(order_id)` → its `let`; in `requests/basic.rq` with env `local`, `base_url` → the `env local` block of `requests/shared.rq`.
- **B20** Find all references (Shift+F12) on `api` inside `<api>` → the declaration in `api.rq` and the `<api>` of `orders.rq` and `invoices.rq`; on `order_id` → declaration and use.
- **B21** Rename (F2) `api` in `editor/api.rq` to `base_api` → declaration and both `<…>` in `orders.rq` and `invoices.rq` change. Rename `order_id` → both occurrences. Rename to `1bad` → refused with `Invalid name`. Undo.
- **B22** In `editor/invoices.rq`, rename `invoice_id` → its `[required(...)]` and its use. Rename `customer_id` → refused: `Cannot rename 'customer_id' only in this request: its endpoint also uses it…`. Undo.
- **B23** Format Document on `editor/unformatted.rq` → `let echo = "http://localhost:8080";`, `ep formatting( url: echo, qs: "v=1" ) {`, the three body lines indented 4 spaces and `body: ${"a":1, "b": "two"}`; the multi-line string and the comment text unchanged; formatting again changes nothing. Undo.

## C. Lint and quick fixes

- **C1** Open `editor/lint.rq` → warnings (not errors), source `rq lint`: `json_body_as_string` (5:21), `manual_auth_header` and `hardcoded_secret` (line 7), `unused_lint_suppression` (9:23). Each message ends with its suggested fix.
- **C2** Quick Fix (⌘. / Ctrl+.) on `json_body_as_string` → *Suppress json_body_as_string on this line / for this statement / for this file*; pick *statement* → an `// rq-lint-ignore json_body_as_string` line above and the warning gone. Undo.
- **C3** Quick Fix on `hardcoded_secret` → no *for this file* option.
- **C4** Quick Fix on `unused_lint_suppression` → *Remove unused suppression* (preferred); applying it deletes the comment.
- **C5** Change the comment to `// rq-lint-ignore no_such_rule` → `invalid_lint_suppression`, with no quick fix. Undo.
- **C6** Set `rq.lint.enabled` to `false` → every `rq lint` warning disappears without reloading; the `errors/` errors stay. Set it back.

## D. Explorers

- **D1** Open the RQ activity bar → **Requests** lists folders `auth`, `editor`, `errors`, `requests`; `ignored/hidden` is missing (`.rqignore`). Delete `.rqignore` → `ignored` appears; restore it.
- **D2** Expand `requests` → endpoints `users`, `httpbin`, `items` with their requests (`users` › `list`, `get`, `create`), then top-level requests.
- **D3** A **Parse Errors (3)** node at the top; its tooltip lists `syntax_error.rq`, `validation_error.rq` and `duplicate_name.rq` (the other `errors/` files parse); the other requests are still there.
- **D4** Hover `orders` › `list` → `orders/list`, `List every order` and `File: …/editor/orders.rq`. Hover the `orders` endpoint → `Orders of the shop`.
- **D5** `editor` lists `health` three times: once for `api.rq` and once for each file that imports it. Hover the imported ones → also `Declared in: …/editor/api.rq`; the one of `api.rq` has no `Declared in`.
- **D6** Click `orders` › `get` → `editor/orders.rq` opens at the request. Right-click → **Open Request File** does the same. Click the `orders` endpoint node → its declaration.
- **D7** Collapse a folder, reload the window → it stays collapsed. **Collapse All** collapses everything.
- **D8** Create `requests/new.rq` with `rq brand_new("http://localhost:8080/new");` and save → it appears without Refresh; rename the file → follows; delete it → gone. Unsaved edits show only after saving.
- **D9** **Refresh** in the view title reloads the list.
- **D10** The **Environment: None** row is at the top. Environment button → quick pick of every env plus **None**; pick `local` → row says `local` and a notification confirms. **RQ: Select Environment** from the palette does the same.
- **D11** Select `production` → row and icon red; `staging` → green.
- **D12** Move `syntax_error.rq`, `validation_error.rq` and `duplicate_name.rq` out of the workspace (the check is skipped while any file fails to parse). Select `staging`, rename `env staging` to `env stage` and save → row shows `staging (not found)` with a warning icon. Undo and move the files back.
- **D13** Reload the window → the selected environment is kept.
- **D14** **Configuration** view (collapsed by default) → **Environments** lists every `env`; **Auth** lists every provider with its type (`oauth_cc` › `oauth2_client_credentials`).
- **D15** Click `production` → `requests/confirm.rq` at `env production`; click `oauth_cc` → `auth/shared.rq` at its declaration.
- **D16** Add an `env tmp { a: "1", }` to any file and save → it appears; **Refresh** in the view title also reloads. Undo.

## E. Running requests

- **E1** Run `get_basic` → spinner on the request, **Running request: get_basic** notification, results tab with `200` for `GET http://localhost:8080/test`.
- **E2** Run `env_demo` with env None → `http://localhost:8080/test`; env `local` → `http://127.0.0.1:8080/test`; env `alt` → `http://localhost:8080/alt`.
- **E3** Run `shared_with_env` with env None or `alt` → **Error** tab: `Unresolved variable: 'base_url'`; env `local` → `http://localhost:8080/test`.
- **E4** Run `users` › `get` → `http://localhost:8080/users/123?v=1`, header `X-Uat: endpoint`. **Run with Variables** (second inline button), enter `user_id=321`, then an empty value → `/users/321?v=1`.
- **E5** Run `users` › `create` → prompts for `user_name` and `user_role`; with `Alice` / `admin` → `POST http://localhost:8080/users?v=1`, body `{"name": "Alice", "role": "admin"}`. Escape a prompt → nothing is sent.
- **E6** **Run with Variables** on `tenant_info` with `tenant=other` → error `Variable 'tenant' is protected and cannot be overridden at run time`; nothing sent.
- **E7** env None, run `items` › `delete` → modal *Run DELETE http://localhost:8080/items/1…?* (*The request is marked [confirm].*). Close → not sent; **Run** → sent.
- **E8** Run `items` › `get` with env None → no dialog; with env `production` → dialog naming `production`.
- **E9** Run `httpbin` › `slow` → cancel it from each place, one run each: the stop button replacing ▶, **Cancel** on the notification, **Cancel** replacing **Run Again** in the results tab, **RQ: Cancel Running Request** → run abandoned, no error tab, the **RQ** output says it was cancelled.
- **E10** While `slow` runs, run another request → warning `Request 'httpbin/slow' is already running…`; ▶ buttons and **Run Request** are disabled.
- **E11** Run `get_timeout` → after 2 s an **Error** tab with a plain-text timeout message, also in the **RQ** output.
- **E12** `docker stop rq-echo`, run `get_basic` → **Error** tab with method, URL, headers and a plain-text connection error. Start the echo server again.
- **E13** Edit `get_basic`'s path without saving and run → the saved version is sent.

## F. Results panel

- **F1** Run `get_with_headers` → name, `GET` and URL with a copy button; status `200` colored as success; elapsed time.
- **F2** **Request Headers (n)** and **Response Headers (n)** start collapsed; expanding shows `Accept: application/json` and `X-Uat: basic`; the per-header and copy-all buttons copy `Name: value` lines.
- **F3** The body (echo JSON) is a tree: nodes expand and collapse. Body **Copy** → the raw body; the button turns into a check mark briefly.
- **F4** Run `httpbin` › `html` → **Preview** renders the page sandboxed; **Source** shows the markup.
- **F5** Run `httpbin` › `not_found` → `404` shown as a normal response, colored as an error, not an **Error** tab.
- **F6** Run `httpbin` › `image` → *Binary body (image/png, …)* with its path; **Open** shows the image in VS Code; **Reveal in file explorer** reveals it; **Copy** copies the path.
- **F7** Run `httpbin` › `saved` → body written to `requests/downloads/uuid.json`, panel shows that path; the file stays after a reload.
- **F8** Run `httpbin` › `slideshow` → opens on **View**: title, author, `status 200` and a two-row table styled by Pico in the current theme; **Body** shows the JSON tree.
- **F9** Edit `requests/views/slideshow.html` (e.g. add `<p>edited</p>`) and save → **View** re-renders without a new request; switching the color theme re-renders it too.
- **F10** Run `httpbin` › `broken_view` → **View** shows `undefined filter: shout` and **Open view**, which opens `broken.html` at line 2.
- **F11** Change `slideshow`'s path to `/status/404`, save, run → body shown as usual with *View not applied: the response status is 404*. Undo.
- **F12** `rq.results.tabMode` = `single` → two different requests reuse one tab. `perRequest` → one `RQ: <request>` tab per request, rerunning reuses it. `perExecution` → every run opens `RQ: <request> (<time>)`.
- **F13** In `perExecution`, click **Run Again** and body **Copy** in an older tab → they act on that tab's request and body, and refresh that tab.
- **F14** **Run with Variables** on `users` › `get` with `user_id=321`, change env, **Run Again** → keeps `321`, uses the newly selected env.

## G. Authentication

Keycloak running, env as named, request `auth` › `basic` unless stated. **Check** means the request header `Authorization: Bearer <token>` in the results tab.

- **G1** env `bearer_env` → `Bearer some-token`, no browser.
- **G2** env `oauth_ac_vscode_env` → browser login, *Open Visual Studio Code* prompt, request completes; **Check**.
- **G3** Same env, run `basic_with_required`, `foo=bar` → URL `…/oauth_ac_vscode/bar`, no new login (token cached); **Check**.
- **G4** env `oauth_ac_custom_env` → listener on `localhost:3000`, browser shows the success page; **Check**.
- **G5** env `oauth_ac_external_env` → after login the browser lands on `example.com/callback?code=…`; paste that URL in the input box; **Check**.
- **G6** env `oauth_cc_env` → no browser; **Check**.
- **G7** env `oauth_cc_cert_env` → no browser, token via `rq-uat-cc-cert.p12`; **Check**.
- **G8** env `oauth_implicit_vscode_env` → browser login, back to VS Code; **Check**.
- **G9** Start a sign-in and cancel the run before logging in → the wait stops, no error tab.
- **G10** **RQ: Get OAuth2 Token** → environment picker with the explorer's env preselected; pick `oauth_ac_vscode_env`, then only the `oauth2_authorization_code` / `oauth2_implicit` providers; pick `oauth_ac_vscode` → **Copy Token** copies it. Run again → no browser (cached).
- **G11** **RQ: Clear OAuth2 Cache**, then G10 → browser opens again.

## H. MCP server

- **H1** **MCP: List Servers** → **rq** listed and running, no configuration added.
- **H2** In Copilot Chat agent mode, the tools picker lists `validate_rq`, `lint_rq`, `list_requests`, `get_rq_reference`, `run_request` under **rq**.
- **H3** Ask *"list the requests of this workspace"* → it calls `list_requests` on `tests/uat`.
- **H4** Ask *"run the items delete request"* → it asks for confirmation before sending.

## I. Debug logging

- **I1** `rq.debugLogging` on, run `auth` › `basic` with env `bearer_env` → **RQ** output shows `[rq]` lines: files parsed, environment, secret sources by name, the request with `Authorization: ***`, and the response status. No reload needed.
- **I2** Turn it off and run again → no `[rq]` trace.
