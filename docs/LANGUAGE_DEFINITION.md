---
layout: default
title: Language Definition
nav_order: 6
---

{% raw %}

# Language Definition

This document describes the rq language. It is a work in progress and will evolve as the language stabilizes.

## Formatting & Style

rq has a small set of formatting conventions intended to keep files readable and consistent:

- **Identifiers in snake_case**: Request names, variable names (`let`), environment names (`env`), and keys inside `env` blocks must use snake_case: all lowercase, alphanumeric characters (`a`–`z`, `0`–`9`) and underscores (`_`), with words separated by `_`.
- **Braces on the same line**: Blocks such as `env` and `ep` open their braces on the same line as the declaration:

  ```
  env local {
    base_url: "http://localhost:8080",
  }
  ```

	This style applies uniformly across the language for any construct that uses braces.

## Comments

rq supports two types of comments:

1. **Single-line comments**: Start with `//` and extend to the end of the line.

  ```
  // This is a single-line comment
  rq get("http://example.com"); // Comment at the end of a line
  ```

2. **Block comments**: Enclosed in `/*` and `*/`. They can span multiple lines.

  ```
  /* This is a comment
     that spans multiple
     lines */
  rq get("http://example.com");
  ```

### Suppressing lint findings

A single-line comment that starts with `rq-lint-ignore` silences lint rules.

```
// rq-lint-ignore <rule>[, <rule>...][: <reason>]
// rq-lint-ignore-file <rule>[, <rule>...][: <reason>]
```

- `rq-lint-ignore` on its own line applies to the statement directly below it: a whole `rq`, `ep`, `let`, `env`, `auth` or `import`, attributes included. Inside a block or a list — an `env`, an `auth` provider, a `$[...]` or a `${...}` — it applies to the next entry only.
- `rq-lint-ignore` at the end of a line of code applies to that line only. A finding reported on another line of a multi-line statement is not covered — put the directive above the statement instead.
- `rq-lint-ignore-file` applies to the whole file, wherever it is written, and must be on its own line.
- Rule ids are the ones lint findings report, separated by commas — every finding names its rule, and [Lint Rules](LINT_RULES.md) lists them all. At least one is required; there is no catch-all.
- The reason after `:` is optional and free text.
- Block comments (`/* ... */`) are never directives.

```
ep widgets("http://localhost:8080/widgets") {
  // rq-lint-ignore missing_body_on_write: the API rejects any body here
  [method(POST)]
  rq refresh("/refresh");
}

env local {
  api_key: "local-dev-key", // rq-lint-ignore hardcoded_secret: throwaway key for the local mock
}
```

A directive that names an unknown rule or names no rule, and an `rq-lint-ignore-file` that shares its line with code, are reported as `invalid_lint_suppression`; a rule it names that reports nothing in its scope is reported as `unused_lint_suppression`. Neither can be suppressed. Rules that compare a file with its workspace (`duplicated_ep_base`, `duplicated_ep_config`, `base_ep_extension`, `top_level_rq_should_be_ep`) are never reported as unused when the linter runs without the rest of the workspace, since it cannot tell whether they would fire.

## The `rq` Statement

A `rq` statement declares a named HTTP request and specifies how it should be executed (URL, headers, body, etc.).

At its simplest, a request looks like this:

```
// A basic GET request
rq basic("http://localhost:8080/get");
```

Conceptually:

- `rq` is the keyword that introduces a request.
- `basic` is the **request name**. It is how the request is identified in tools like the CLI or the VS Code extension.
- The string in parentheses is the **URL expression** that determines where the request is sent.

When executed, this request performs an HTTP `GET` to `http://localhost:8080/get`.

### HTTP Method

By default, the HTTP method is **GET**. You can change the method in two ways:

1. **Via an attribute** attached to the request:

   ```
   [method(POST)]
   rq basic("http://localhost:8080");
   ```

   This sends an HTTP `POST` to `http://localhost:8080/`.

2. **Via the request name when it matches a standard method name** (e.g. `get`, `post`, etc.). For example, the following is interpreted as a `POST` request, even without an explicit attribute:

   ```
   rq post("http://localhost:8080");
   ```

The exact resolution rules and supported attributes will be documented in a dedicated [Attributes](#attributes) section. For now, you can think of `rq` as always producing a concrete HTTP method for each request.

### Parameters: URL, Headers, Body

An `rq` statement can take up to three main parameters:

1. **URL** (required)
2. **Headers** (optional)
3. **Body** (optional)

These parameters can be passed **positionally** or using **named parameters**.

#### Positional form

The positional form is concise and works well for simple cases:

```
// URL only
rq basic("http://localhost:8080/get");

// URL + headers
rq get("http://localhost:8080/get", $[
  "header-1": "value-1",
  "header-2": "value 2",
]);

// URL + headers + JSON body (object)
rq post(
  "http://localhost:8080/post-obj",
  $[
    "X-Example-Header": "example-value",
  ],
  ${"greeting":"hello","value":123}
);

// URL + headers + string body
[method(POST)]
rq post_string("http://localhost:8080/post-string", $[
  "Content-Type": "text/plain"
], "hello world");
```

Semantics in these examples:

- The first argument is always the URL expression.
- The second argument, when present, is a **headers map**. Each entry is a header name/value pair. Header names are case-insensitive; the runtime will typically normalize them.
- The third argument, when present, is the **body**. It can be:
	- A JSON-like object literal introduced with `${...}` (sent as JSON, with a `Content-Type: application/json` header added unless the request already sets `Content-Type`).
  - A plain string literal (sent as-is, with no `Content-Type` unless the request sets one).

If no body is provided, an empty body is sent.

#### Named-parameter form

For more complex requests, you can use named parameters, which make the role of each argument explicit and allow omitting any of them:

```
// Fully named
rq named_params_request(
  url: "http://localhost:8080/get",
  headers: $[
    "X-Test": "named-params",
  ],
  body: ${"test": "named_parameters"}
);

// Only URL as named parameter
rq named_partial(url: "http://localhost:8080/simple");

// Mix: positional URL + named headers
rq mixed_params("http://localhost:8080/mixed", headers: $[
  "X-Mixed": "positional-url-named-headers",
]);
```

Rules for named parameters:

- Supported names for `rq` are currently: `url`, `headers`, and `body`.
- There is **no `qs` parameter on `rq`** — only `ep` has one. The positional arguments of `rq` are `url`, `headers`, `body` in that order, so `rq get(user_id, $["v": "1"])` sets the HTTP header `v: 1`, not the query parameter `?v=1`. Put a query string that applies to every child request in the endpoint's `qs`; put one that belongs to a single request in that request's URL string.
- Each of these parameters may appear **at most once** in a given request.
- You may mix positional and named arguments, but the effective meaning must be unambiguous. A common pattern is positional `url` plus named `headers` and/or `body`.

## Variables

rq supports variables that you can define with `let` and then reuse in `rq` statements for URLs, headers, and bodies.

```
let base_url = "http://localhost:8080";

// Uses the value of base_url ("http://localhost:8080")
rq test_bare_url(base_url);
```

Variables can also be combined with interpolation syntax inside strings to build URLs and other values:

```
let host = "http://127.0.0.1:8080";

rq get("{{ host }}");

let inline = "yes";
let h = $[
  "Accept": "application/json",
  "X-Inline": "{{ inline }}",
];

rq inline_mix("{{host}}/get", h);
```

In these examples:

- `let` defines variables whose values can be referenced later.
- `{{ ... }}` performs inline interpolation of the variable into a string.
- You can use variables directly (e.g. `test_bare_url(host)`) or inside interpolated strings (e.g. `"{{host}}"`).

### Data types

Variables can hold several kinds of values that appear throughout rq files: strings, header-style dictionaries, and JSON bodies.

#### Strings (including multiline)

The most common values in rq are strings, used in URLs, headers, bodies, and environment values.

String literals can span multiple lines. Newlines and indentation inside the quotes are preserved in the final value, which makes it convenient to work with multiline content:

```
let var_body = "Line 1
Line 2";

[method(POST)]
rq multiline_strings(
  url: "http://localhost:8080
  /post",
  headers: $[
    "Content-Type": "text/plain",
    "X-Multiline": "Line 1
Line 2",
    "X-Indented": "Line 1
    Line 2",
    "X-Var": "{{var_body}}",
  ],
  body: var_body
);
```

In this example the line breaks in `var_body`, the URL, headers, and body are all kept as-is when the request is sent.

String literals also support the following escape sequences:

| Sequence | Character |
|----------|-----------|
| `\"` | Double quote `"` |
| `\'` | Single quote `'` |
| `\\` | Backslash `\` |
| `\n` | Newline |
| `\t` | Tab |
| `\r` | Carriage return |

```
rq post_escaped("http://localhost:8080/post-string", $[
  "Content-Type": "text/plain"
], "This is the \"body\"");
```

#### Dictionaries with `$[...]`

The `headers` parameter in `rq` and `ep` uses a dictionary-like literal introduced with `$[` and written with `"key": "value"` pairs. These values can also be stored in variables:

```
let default_headers = $[
  "Accept": "application/json",
  "X-App": "rq-demo",
];

rq with_headers("http://localhost:8080/get", default_headers);
```

These dictionaries are typically used for HTTP headers, but the structure is general: a map from string keys to string values, where values can also include interpolations like `"{{inline}}"`.

#### JSON bodies with `${...}`

For request bodies, rq supports JSON object literals introduced with `${...}`. You can pass them directly as the `body` parameter or assign them to variables:

```
let payload = ${"greeting": "hello", "value": 123};

[method(POST)]
rq send_json(
  "http://localhost:8080/post-obj",
  $[],
  payload,
);
```

Keys must be strings, and values can be numbers, strings, booleans, or nested JSON structures. String values inside `${...}` also support interpolation, so you can write entries like `"token": "{{api_token}}"`.

A JSON body, whether a `${...}` literal or the result of `io.read_json`, is sent with a `Content-Type: application/json` header unless the request already sets `Content-Type`.

Variables follow an override model: the same name can be defined in several places, and higher-precedence sources overwrite lower-precedence ones.

**Precedence summary (from highest to lowest):**

`execution-time variables` **>** `secrets` **>** `environment` **>** `file let`

A [protected variable](#protected-variables) is the exception: only the `let` that declares it and the `env` blocks can give it a value, and a definition in any layer above `environment` is an error instead of an override.

If a variable name cannot be found in **any** of these sources, the engine will treat it as an error and fail the request rather than silently falling back to an empty value.

Environments and secrets are described in detail in the later sections [Environments](#environments) and [Secrets](#secrets).

In more detail, rq combines variables from these layers, in **increasing precedence**:

1. **Local file definitions (`let`)**: Defaults defined in the current file (including block-local and surrounding `let` bindings).
2. **Environment values**: The active **environment** (for example, values defined in `env local { ... }`) can override file-level `let` bindings with the same name (see [Environments](#environments)).
3. **Secrets**: Configured **secret providers** can override both environment values and file-level definitions (see [Secrets](#secrets)).
4. **Execution-time variables**: **Runtime variables** passed to the execution engine (for example, via the CLI or VS Code extension) have the highest precedence and can override all previous sources.

Within each layer, if a variable with the same name is defined multiple times, the **last definition wins**. Interpolation (e.g. `"{{host}}"`) is applied after this merge, using the final value obtained after all overrides.

### Protected variables

`protected let` declares a variable whose value only the `.rq` files themselves decide: the file-level declaration and the `env` blocks. Nothing from outside them can replace it — not a secret (`.env` file or `RQ__` OS variable), not an execution-time variable (CLI `-v`, a value typed into the VS Code extension, the MCP server's `variables`), and not a `let` inside an `ep` or a `[required(...)]` attribute.

```
protected let base_url = "http://localhost:8080";

env production {
  base_url: "https://api.example.com",
}

env staging {}   // keeps "http://localhost:8080"

rq health("{{base_url}}/health");
```

- The marker goes once, on the top-level declaration. `env` blocks never repeat it: every environment may set the variable, and one that does not keeps the declared value. The protection holds whichever environment is selected.
- A protected variable is declared once. Another `let` or `protected let` with the same name — in the same file, in an imported one, or inside an `ep` — is an error, and so is `[required(name)]`. `check` reports each one at the name that redefines it.
- Order does not matter here, unlike the "last definition wins" rule of [Imports](#imports): a `let` written after the `protected let` and one written before it are both errors, even though the merge would let the later one win. The first `protected let` in the merged file, imports counted where their `import` statement is, is the declaration; every other definition of the name is reported.
- These errors make the whole file invalid, like a syntax error: no request in it runs or is listed, not only the ones that use the variable.
- At run time, a secret or an execution-time variable with the same name stops the request before anything is sent, in the CLI, the VS Code extension and the MCP server alike. It does so even when the request does not use the variable: the name being present is enough. A `.env` key scoped to one environment (`ENV__LOCAL__BASE_URL`) fails only the runs against that environment, and `check` only sees it when that environment is selected with `-e`.
- `protected` is only allowed on top-level declarations; inside an `ep` it is a parse error.
- `protected` is a reserved word, like `let`, `rq`, `ep`, `env`, `auth` and `import`: it cannot name a variable, a request, an endpoint, an auth provider or an `env` key.
- Protection covers the binding, not what its value refers to: in `protected let url = "{{host}}/api";`, `host` keeps its own rules.

#### Variables that every environment must set

Leave the value out when no default makes sense:

```
protected let base_url;

env local {
  base_url: "http://localhost:8080",
}

env production {
  base_url: "https://api.example.com",
}
```

The value then comes only from the selected environment:

- `check` reports every environment that does not set the variable, at the environment's name.
- With no environment selected, or with one that does not set it, using the variable reports `Unresolved variable: 'base_url': it is declared as 'protected let base_url;', so an environment must set it`, and running a request that uses it fails before sending.

## Functions

rq includes a small set of built-in functions that you can call in expressions (for example in `let` bindings, URLs, headers, or bodies). Functions are namespaced using the form `namespace.name(...)`.

The currently supported namespaces and functions are:

- `random.guid()`
- `datetime.now()` and `datetime.now(format)`
- `io.read_file(path)`
- `io.read_json(path)`

### `random.guid()`

Generates a new random GUID/UUID v4 as a string:

```
let id = random.guid();
rq get("http://localhost:8080?id={{id}}");
```

Example of the resulting HTTP request (values will vary):

```http
GET /?id=550e8400-e29b-41d4-a716-446655440000 HTTP/1.1
Host: localhost:8080
```

### `datetime.now()`

Returns the current local date-time as a formatted string.

- Without arguments, it produces an ISO-like timestamp (e.g. `2024-03-05T12:34:56.789+0100`).
- With a `format` string, it uses a simplified pattern based on `strftime`, with a few shortcuts like `yyyy`, `MM`, `dd`, `HH`, `mm`, and `ss` that are internally mapped to the appropriate `strftime` specifiers.

```
let d = datetime.now();
let f = datetime.now("yyyy-MM-dd");

rq get("http://localhost:8080?d={{d}}&f={{f}}");
```

Example of the resulting HTTP request (values will vary):

```http
GET /?d=2024-03-05T12:34:56.789+0100&f=2024-03-05 HTTP/1.1
Host: localhost:8080
```

### `io.read_file()`

Reads the contents of a text file relative to the current `.rq` file and returns it as a string:

The path argument can be relative; its base context is always the directory of the current `.rq` file.

```
// data.txt lives next to this .rq file
rq sys_body(
  "http://localhost:8080/api/upload",
  $["Content-Type": "text/plain"],
  io.read_file("data.txt"),
);
```

You can also pass interpolated file names:

```
let base_filename = "data.txt";
let my_file = base_filename;

rq test_import_reference(
  "http://localhost:8080/api/upload",
  $["Content-Type": "text/plain"],
  io.read_file("{{my_file}}"),
);
```

### `io.read_json()`

Reads a JSON file relative to the current `.rq` file and returns it as a **JSON value** rather than a string. The file must contain valid JSON; if it does not, rq reports the parse error before sending anything.

Because the result is typed as JSON, rq sends it with `Content-Type: application/json` unless you declare a content type yourself:

```
// users-post.json lives next to this .rq file
rq post(
  "http://localhost:8080/users",
  body: io.read_json("users-post.json"),
);
```

This is the difference between the two: `io.read_file()` always yields a string, whatever the file is named, so a body loaded with it is sent without a derived content type. Use `io.read_json()` for JSON payloads and `io.read_file()` for everything else.

Being JSON-typed also means `io.read_json()` cannot be used where a string is required — a url, a query string or a header value — and rq reports that as a type error during analysis.

Unknown function namespaces or names, or invalid arguments (for example calling `datetime.now` with more than one argument) will result in errors during analysis before any request is executed.

## Value types

Every value in rqlang has one of three types:

| Type | Written as |
|---|---|
| string | `"text"`, `io.read_file(...)`, `random.guid()`, `datetime.now()` |
| JSON | `${ ... }`, `io.read_json(...)` |
| headers map | `$[ "key": "value" ]` |

Each parameter accepts only certain types:

| Parameter | Accepts |
|---|---|
| `url` (on `rq` and `ep`) | string |
| `headers` (on `rq` and `ep`) | headers map |
| a header value inside `$[ ... ]` | string |
| `body` (on `rq` only) | string or JSON |
| `qs` (on `ep` only) | string |

A variable takes the type of the value it holds, and a variable that references another takes that one's type. Using a value where its type is not accepted is a type error reported before any request runs, for example:

```
let h = $["X-Token": "abc"];
rq get(h);
```

```
Variable 'h' is a headers map; parameter 'url' expects a string
```

Arrays are not a type: `let a = ["x"];` is rejected at the declaration. A list of header entries is a headers map, written `$[...]`.

## Attributes

Attributes are annotations written in square brackets that modify how a request behaves. They are placed immediately above an `rq` or `ep` statement (and, for `ui.color` and `confirm`, above an `env` statement). Most take one argument in parentheses; `confirm` is written bare, with no parentheses:

```
[method(POST)]
rq basic("http://localhost:8080");

[timeout(10)]
rq get("http://localhost:8080/get");

[auth("test_auth")]
rq secured("http://localhost:8080/protected");
```

The following attributes are currently supported:

- `method`
- `timeout`
- `auth`
- `required`
- `doc.description`
- `confirm` (on `rq`, `ep` and `env`, see [`confirm` attribute](#confirm-attribute))
- `output` (on `rq` and `ep`, see [`output` attribute](#output-attribute))
- `ui.view` (only on `rq`, see [`ui.view` attribute](#uiview-attribute))
- `ui.color` (only on `env`, see [Marking an environment with a color](#marking-an-environment-with-a-color))

### `method` attribute

The `method` attribute overrides the HTTP method used for a request, regardless of the request name:

```
[method(POST)]
rq basic("http://localhost:8080");
```

Even though the request is named `basic`, it will be sent as an HTTP `POST`. This attribute is useful when you want descriptive request names that are not tied to the HTTP verb, or when you need to override the method inferred from the name.

The currently supported standard HTTP methods are:

- `GET`
- `POST`
- `PUT`
- `DELETE`
- `PATCH`
- `HEAD`
- `OPTIONS`

### `timeout` attribute

The `timeout` attribute sets a per-request timeout (in seconds) for the HTTP call:

```
[timeout(10)]
rq get("http://localhost:8080/get");
```

If the request does not complete within the configured timeout, the execution engine will treat it as a timeout error. The value passed to `timeout(...)` must be a valid number (or an expression that resolves to one); otherwise the engine will fail with a validation error before sending the request.

### `auth` attribute

The `auth` attribute associates an authentication configuration with a request. Its exact behavior and supported providers are described in the [Auth](#auth) section.

### `required` attribute

The `required` attribute declares that a named variable **must be supplied at runtime** before the request can be executed. If the variable is missing when the request runs, execution is stopped and an error is reported.

```
[required(user_id)]
rq get("http://localhost:8080/users/{{user_id}}");
```

You can apply `required` multiple times on the same request, once per variable:

```
[method(POST)]
[required(user_name)]
[required(user_role)]
rq create(body: ${"name": "{{user_name}}", "role": "{{user_role}}"});
```

`required` **declares** the variable, and its scope is the `rq` statement it is attached to: the attributes and the arguments of that request. The value always comes from the runtime — a `let`, an environment entry or a secret with the same name never satisfies it — so inside that request the declaration shadows any outer variable of the same name. Two requests that each declare `[required(resource_id)]` hold two independent variables that happen to share a name:

```
let resource_id = "1";

ep items("http://localhost:8080/items") {
  rq list("?from={{resource_id}}"); // the outer let

  [required(resource_id)]
  rq get(resource_id);              // declared by get

  [required(resource_id)]
  rq delete(resource_id);           // declared by delete
}
```

Tools that follow references honour this scope: renaming `resource_id` inside `get` changes only `get`, and renaming the `let` changes the `let` and `list` but neither request that declares its own. Names written outside the request are not part of that scope, with one exception: the runtime value also reaches the enclosing endpoint's `url`, `headers`, `qs` and attributes, which every request of the endpoint shares. Finding references from inside the request lists those uses too, and renaming from there is refused, because the new name could not reach the endpoint without changing its other requests.

The exact enforcement behaviour differs by tool:

- **CLI** — see [`rq request run` and required variables](CLI.md#required-variables) for how to supply values via `--var` and what error code is returned when they are missing.
- **VS Code extension** — see [Required variables](VSCODE_EXTENSION.md#required-variables) for how the extension prompts you for missing values before executing.

### `doc.description` attribute

The `doc.description` attribute documents what a request or an endpoint is for, in plain language:

```
[doc.description("Users of the platform")]
ep users("http://localhost:8080/users") {
  [doc.description("List every user, newest first")]
  rq list();

  [doc.description("Get one user by id")]
  [required(id)]
  rq get(id);
}
```

- The value is a single string literal, in double or single quotes, with the usual escapes (`\"`, `\n`, ...). Identifiers, numbers and variables are not accepted.
- The text is taken literally: `{{...}}` inside it is not interpolated, is not a variable reference and never produces an unresolved-variable error.
- It may appear at most once per statement, on `rq` and `ep` statements only.
- A request does not inherit the description of its endpoint, nor an endpoint the description of its template: each one describes its own statement.
- It is metadata only: it does not define a variable and never changes what a request sends.
- Tools show it next to the request: `rq request show` prints it, the VS Code extension uses it in the Requests view tooltip, and the MCP server's `list_requests` returns it (with the endpoint's as `endpoint_description`) so that an assistant can find the request a user describes in their own words.

### `confirm` attribute

`confirm` marks requests that must not go out without someone saying yes, typically everything that touches production or deletes data. Every tool that runs requests asks before sending one:

```
env local {
  base_url: "http://localhost:8080",
}

[confirm]
env production {
  base_url: "https://api.example.com",
}

ep users("{{base_url}}/users") {
  rq list();

  [confirm]
  [required(id)]
  rq delete(id);
}
```

- It is written bare: `[confirm]`. It takes no arguments, so `[confirm()]` is a parse error.
- It is valid on `rq`, `ep` and `env` statements, at most once per statement.
- A request needs confirmation when `confirm` is on the request itself, on its endpoint (or a template the endpoint extends), or on the environment it is run against. In the example, `users.delete` always asks and `users.list` asks only against `production`.
- It is inherited: an endpoint passes it to its requests and a template to the endpoints that extend it. A request cannot opt out of a `confirm` it inherits.
- It never changes what a request sends. It only decides whether a tool asks first:
  - **CLI** — `rq request run` asks on the terminal before sending a marked request and sends it only on `y`/`yes`. Without a terminal (a script, CI) it does not send it and exits with code 9, unless `--yes` is passed. See [`rq request run`](CLI.md#rq-request-run).
  - **VS Code extension** — a modal dialog asks before the request is sent, on every run and on **Run again**.
  - **MCP server** — an assistant asks the user before a marked request, and also before every write (`POST`, `PUT`, `PATCH`, `DELETE`) whether marked or not, since nobody is watching it type. See [`run_request`](MCP_SERVER.md#run_request).
- `rq request show` reports the outcome for the chosen environment as `confirmation_required`.

### `output` attribute

`output` chooses where a response body is written to a file instead of the temporary folder or the screen:

```
[output("downloads/")]
ep base("https://api.example.com");

[output("reports/")]
ep reports<base>("/reports") {
  rq list();                         // JSON: printed; a binary body goes to downloads/reports/

  [output("report-{{id}}.pdf")]
  [required(id)]
  rq get(id);                        // written to downloads/reports/report-<id>.pdf
}
```

- The value is a single string, in double or single quotes, in which `{{...}}` is interpolated. It may appear at most once per statement, on `rq` and `ep` statements (templates included).
- **Folder or file.** A value whose text ends with `/` (or `\`), or whose last segment is `.` or `..`, names a folder; any other value names a file. It is decided on the text as written, so `"{{dir}}/"` and `"{{dir}}/."` are folders and `"{{path}}"` is a file whatever the variables hold. A folder keeps the automatic file name: the `filename` of the `Content-Disposition` header, or else the request name with an extension that matches the `Content-Type`.
- **Where it applies.**
  - On an `rq`, every body of that request is written to the file, text or binary.
  - On an `ep`, the value must be a folder. It only replaces the temporary folder for the binary bodies of its requests; a text body is still printed. A request with its own `output` follows the rule for `rq`.
- **Relative paths.** A relative value is resolved against the folder inherited from the endpoint and its template, in that order, the same way a request URL is appended to its endpoint's. Without an inherited folder, it is resolved against the directory of the `.rq` file where the attribute is written. An absolute value ignores the inherited folder.
- **Allowed locations.** After resolving `.` and `..`, the path must stay inside the source: the folder passed to `-s/--source` in the CLI (the file's folder when it is a file), the workspace folder in the VS Code extension. A symbolic link along the path must lead inside the source too, and the file itself is never written through a link. Otherwise nothing is written, and the request reports why.
- **What is written.** The body exactly as received, byte for byte. Missing folders are created and an existing file is overwritten.
- **What is not written.** A response whose final status is not `2xx` is never written: it is shown as usual, its text printed and a binary body saved to the temporary folder. A `2xx` response without a body is not written either, so an existing file is left untouched. In both cases the request reports that the body was not written to `output`.
- **Reporting.** Every tool shows where the body was written instead of showing the body, and if the file cannot be written, it still shows the rest of the response with the reason; a text body is then shown as if there were no `output`, so it is never lost. `rq request show` reports the resolved path and whether it applies to every body or only to binary ones.
- The MCP server ignores it: it never writes files.
- `rq request run -o <PATH>` replaces it for that run, see [`rq request run`](CLI.md#rq-request-run).
- It never changes what a request sends.

### `ui.view` attribute

`ui.view` names an HTML template that the VS Code extension uses to present the JSON response of a request, picking the fields it needs and laying them out, the way XSLT presents XML:

```
ep orders("{{base_url}}/orders") {
  [ui.view("views/orders.html")]
  rq list();
}
```

- The value is a single string, in double or single quotes. It is a path taken literally: `{{...}}` inside it is not interpolated.
- It is valid only on `rq` statements, at most once per request. Using it on an `ep` or an `env` is a parse error. It is not inherited: a view describes the response of one request.
- A relative path is resolved against the directory of the `.rq` file where the attribute is written; an absolute path is used as is.
- After resolving `.` and `..`, the file must be inside the source, as for [`output`](#output-attribute): the folder passed to `-s/--source` in the CLI (the file's folder when it is a file), the workspace folder in the VS Code extension. A symbolic link must lead inside the source too.
- `rq check` reports a view that is outside the source or does not exist, at the position of the path. It does not read the template, so a template with errors is only reported when the extension renders it.
- `rq request show` reports the resolved path as `view`, and `view_error` when the file cannot be used.
- Only the VS Code extension renders it (see [Response views](VSCODE_EXTENSION.md#response-views)). The CLI and the MCP server print and return the response as usual.
- It never changes what a request sends.

## Environments

Environments allow you to group variable values under a named context (such as `local`, `dev`, or `production`) and then run the same `.rq` file against different backends or settings without changing the file itself.

### Declaring environments

You declare an environment with the `env` keyword, followed by the environment name and a block of key–value pairs.

```
env local {
  base_url: "http://localhost:8080",
}

rq test("{{base_url}}/test");
```

In this example:

- `local` is the **environment name**.
- Inside the braces, each `name: value` entry defines a variable that is available when the `local` environment is active.
- The `rq test` request uses `{{base_url}}`, which will be resolved from the active environment (or overridden by a higher-precedence source, such as secrets or execution-time variables).

You can declare multiple environments in the same file:

```
env dev {
  api_url: "https://dev.api.com",
}

env staging {
  api_url: "https://staging.api.com",
}

env production {
  api_url: "https://api.com",
}

rq test("{{api_url}}/test");
```

The rq tools (CLI and VS Code extension) can list available environment names and let you choose which one to activate when running requests.

**If no environment is provided and a variable can only be resolved from an environment, the system will return an error because the variable cannot be found.**

### Marking an environment with a color

The `ui.color` attribute marks an environment with a color, so that tools can make it stand out when it is selected. It is meant to flag environments that need extra care, such as `production`:

```
[ui.color(red)]
env production {
  api_url: "https://api.com",
}
```

The value is one of a fixed palette, written as a bare lowercase identifier: `red`, `orange`, `yellow`, `green`, `blue` or `purple`. Strings, variables and interpolation are not accepted.

- `ui.color` is valid only on `env` statements; using it on `rq` or `ep` is a parse error, and so is using `method`, `timeout`, `auth`, `required`, `doc.description`, `output` or `ui.view` on an `env`. `confirm` is the only other attribute an `env` accepts.
- It may appear at most once per environment.
- It is UI metadata only: it does not define a variable and never changes what a request sends.
- The VS Code extension paints the selected environment in the Requests view with this color (see [Environment color](VSCODE_EXTENSION.md#environment-color)).

### How environments interact with variables

As described in [Variables](#variables), environments participate in the variable precedence chain:

- Values defined inside an `env` block override file-level `let` bindings with the same name.
- Secrets and execution-time variables can then override those environment values.
- A [protected variable](#protected-variables) is the exception: environments may set it, secrets and execution-time variables may not. Declared without a value (`protected let base_url;`), every environment must set it.

This makes it natural to define sensible defaults with `let`, then specialize them per environment using `env`, and finally apply sensitive or deployment-specific overrides via secrets and runtime parameters.

## Secrets

Secrets in rq are variables that **do not live in the `.rq` file itself**, but are injected from external sources. They are meant for values you typically do not want to commit to source control, such as API keys, tokens, or passwords.

Secrets participate in the same variable system as `let` and `env`:

- They are resolved using the same interpolation syntax (`{{name}}`).
- They have higher precedence than environments and file-level `let` bindings, but lower precedence than execution-time variables (see [Variables](#variables)).

### Where secrets come from

rq loads secrets from two main places associated with the source file being executed:

1. A **`.env` file** located next to the source file (or in its directory tree).
2. **Operating system environment variables**.

Both sources are merged following the same "last definition wins" rule used elsewhere.

#### `.env` files

A `.env` file is a simple `KEY=VALUE` file. For example:

```bash
API_KEY=secret-123
API_URL=https://api.example.com

ENV__LOCAL__API_KEY=local-secret
```

Semantics:

- Plain `KEY=VALUE` entries define secrets that apply to **all environments**.
- Entries prefixed with `ENV__<ENV_NAME>__` (for example `ENV__LOCAL__API_KEY`) define secrets that apply **only to that environment** and override the general value for the same key.

The choice of `.env` and the `ENV__<ENV_NAME>__<VAR>` convention is intentional:

- `.env` files are the de facto standard for storing configuration and secrets next to code, and most common `.gitignore` templates already exclude them from version control.
- The `KEY=VALUE` format is deliberately simple but restrictive in the characters and structure it supports. Encoding both the environment name and the variable name into a single key using `ENV__<ENV_NAME>__<VAR>` works within those constraints while still allowing per-environment overrides without changing the `.rq` language syntax.

Inside rq files you can then use these names with interpolation:

```
rq get("{{api_url}}/status", $[
  "Authorization": "Bearer {{api_key}}",
]);
```

When running with the `local` environment active, `ENV__LOCAL__API_KEY` (if present) will override the generic `API_KEY` value.

#### OS environment variables

rq also reads from the process environment using a dedicated naming convention:

- `RQ__NAME=VALUE` defines a secret named `NAME` for **all environments**.
- `RQ__ENV__ENV__NAME=VALUE` defines a secret named `NAME` for a specific environment `ENV`.

Environment keys and OS environment variables are typically written in **UPPERCASE** for readability and alignment with common conventions. Internally, rq normalizes variable names to lowercase when resolving them so that lookups are case-insensitive and behave consistently across `.env` files, OS variables, and other sources. **When these variables are exposed inside rq files, the system will convert their names to snake_case following the recommended style for identifiers.**

These variables are treated like entries from a `.env` file, but live in the OS environment instead of on disk. They are especially useful in CI/CD systems, secret managers, or local shells where you do not want to create or commit a `.env` file.

### How secrets interact with other variables

As described in [Variables](#variables), secrets sit above environments and file-level `let` bindings in the same precedence chain summarized earlier:

`secrets` **>** `environment` **>** `file let`

This lets you keep non-sensitive defaults in `.rq` files or environments, and move actual credentials into `.env` files or OS variables, knowing that the secret value will override the less-sensitive default at runtime.

A secret cannot set a [protected variable](#protected-variables): a request whose secrets include one fails before it is sent, whether or not it uses that variable. Remove the key from the `.env` file or the OS environment instead of scoping it, since no environment accepts it.

## Endpoints

In rq, an endpoint represents a concrete HTTP endpoint in your API (for example `/users`). Inside an endpoint block you define one or more `rq` requests that represent the different **actions** you can perform against that HTTP endpoint (such as listing, creating, or deleting resources), all sharing a common base configuration.

At its simplest, an endpoint looks like this:

```
let user_id = "123";

ep users("http://localhost:8080/api/users") {
  rq list();
  rq get("/{{user_id}}");
}
```

Here:

- `users` is the endpoint name.
- The first argument is the **base URL**.
- The block contains two `rq` statements that define requests relative to the endpoint:
  - `rq list()` resolves to `http://localhost:8080/api/users` (a GET request to the base URL).
  - The `rq get("/{{user_id}}")` request is defined inside the endpoint and is resolved relative to the base URL, resulting in a call to `http://localhost:8080/api/users/123`.

### Endpoint parameters: URL, headers, query string

An endpoint takes `url`, `headers`, and `qs` — note that `qs` exists only here, not on `rq` — and they apply as **defaults** to all child requests:

```
let u = "http://localhost:8080";
let h = $["X-Test": "true"];
let q = "foo=bar";

ep e1(u, h, q) {
  rq get("/get");
}

ep e2(url: u, headers: h, qs: q) {
  rq get("/get");
}
```

Semantics:

- `url` sets the base URL used to resolve child request paths.
- `headers` defines headers that are added to every child request.
- `qs` appends query string parameters to all child requests.

Child requests can add more headers with their own `headers` argument, and more query parameters by writing them into their URL string; these are merged with the endpoint defaults.

You can also pass query string defaults using named parameters:

```
ep api("http://localhost:8080/api", qs: "api-version=1") {
  rq get("/users");
}
```

This produces a request to `/api/users?api-version=1`.

### Attributes inside endpoints

Not all attributes are valid on both `ep` and `rq` statements. The table below shows what is supported where:

| Attribute | `ep` | `rq` |
|-----------|------|------|
| `timeout` | yes  | yes  |
| `auth`    | yes  | yes  |
| `method`  | no   | yes  |
| `required`| no   | yes  |
| `doc.description` | yes | yes |
| `confirm` | yes | yes |
| `output`  | yes (folder only) | yes |
| `ui.view` | no   | yes  |
| `ui.color`| no   | no   |

When an attribute is placed on an `ep` statement, it applies as a default to all `rq` requests inside that endpoint block (except `doc.description`, which only describes the endpoint itself; `confirm` is inherited too, and `output` is a folder that the request's own `output` is resolved against). An `rq` statement can override or extend those defaults with its own attributes.

```
[timeout(20)]
ep users("http://localhost:8080/api/users") {
  [timeout(10)]
  rq list();

  [auth("user_token")]
  rq get("/{{user_id}}");
}
```

In this example, the endpoint `users` defines a base timeout of `20` seconds. The `rq list` action overrides that timeout with `10` seconds, while `rq get` does not specify a timeout and therefore inherits the endpoint-level `20` seconds. Both actions share the same base URL, and `get` also applies the `auth` configuration.

Using `method`, `required` or `ui.view` on an `ep` statement is a parse error.

### Templated endpoints

Endpoints can be used as **templates** and extended by other endpoints using a simple templated-like syntax:

```
let user_id = "123";
ep base(url: "http://localhost:8080", headers: $["X-Base": "1"], qs: "v=1");

ep users<base>("/users") {
  rq get("/{{user_id}}");
}

ep widgets<base>("/widgets") {
  rq list();
  rq list_by_user("/by-user/{{user_id}}");
}
```

In this pattern:

- `base` defines a reusable endpoint template with the common base URL, headers, and query string used across your API.
- `users<base>("/users")` extends `base`, keeping its configuration and adding the `/users` path segment; the `rq get` action then operates on the `/users` endpoint.
- `widgets<base>("/widgets")` does the same for the `/widgets` endpoint, where the `rq list` action uses the same base configuration but a different path.

Endpoint inheritance allows you to factor out common base URLs and headers while still customizing subsets of requests.

## Auth

Authentication in rq is configured through **auth providers**. An auth provider describes how to obtain credentials (for example a bearer token or an OAuth2 access token) and can then be attached to any request using the `[auth("name")]` attribute.

At a high level, you:

1. Declare one or more auth providers with the `auth` keyword.
2. Reference them from requests (or endpoint actions) using the `auth` attribute.

### Declaring auth providers

An auth provider is declared at the top level of an `.rq` file:

```
auth my_auth(auth_type.bearer) {
  token: "{{api_token}}",
}

[auth("my_auth")]
rq get_protected("https://api.example.com/protected");
```

Structure:

- `auth` is the keyword.
- `my_auth` is the **auth provider name** (snake_case, like other identifiers).
- `auth_type.bearer` selects the type of authentication.
- The block `{ ... }` lists configuration fields required by that auth type.

Field values can be:

- A string literal, e.g. `"my-secret-token"`.
- An identifier, e.g. `token_url: mock_url_var`, which is interpreted as `"{{mock_url_var}}"` and resolved using the same variable precedence rules as the rest of the language.

### Conditional Authentication

The name passed to the `auth` attribute determines the auth provider to use. If this name resolves to an empty string, authentication is disabled for that request. This is useful for conditionally enabling authentication based on environment variables or other logic.

```
let auth_provider = ""; // Empty string disables auth

[auth("{{auth_provider}}")]
rq public_request("http://localhost:8080/public");
```

In this example, because `auth_provider` is empty, `rq public_request` will be sent without any authentication headers. If `auth_provider` were set to a valid provider name (e.g., `"my_auth"`), the request would be authenticated using that provider.

For a comprehensive guide on configuring your `auth` artifact — including how to find provider-specific values, OAuth2 flows, redirect URIs, and troubleshooting — see [Auth](./AUTH.md).

### Supported auth types

rq currently supports several auth types, each with its own set of required and optional fields.

#### Bearer token

- **Type identifier**: `auth_type.bearer`
- **Required fields**:
	- `token`: The bearer token value that will be sent as `Authorization: Bearer <token>`.
- **Optional fields**: none.

In practice you will usually supply `token` via variables and secrets rather than hard-coding it in the file.

#### OAuth2 client credentials

- **Type identifier**: `auth_type.oauth2_client_credentials`
- **Required fields**:
	- `client_id`: OAuth2 client identifier.
	- `token_url`: URL of the token endpoint.
- **Optional fields**:
	- `client_secret`: Client secret used to authenticate with the token endpoint.
	- `scope`: Space-separated list of scopes to request.
	- `cert_file`: Path to a certificate file for certificate-based client authentication.
	- `cert_password`: Password for the certificate file, if needed.

This flow always performs a `client_credentials` grant against `token_url` and then uses the returned access token as a bearer token on protected requests. You can use it in two main modes:

- **Client secret mode**: provide `client_secret` (and optionally `scope`). rq will authenticate the client using `client_id` + `client_secret`.
- **Certificate mode**: provide `cert_file` (and optionally `cert_password` and `scope`) but omit `client_secret`. rq will authenticate the client using the configured certificate instead of a shared secret.

#### OAuth2 authorization code

- **Type identifier**: `auth_type.oauth2_authorization_code`
- **Required fields**:
	- `client_id`: OAuth2 client identifier.
	- `authorization_url`: URL where the user authorizes the client.
	- `token_url`: URL of the token endpoint used to exchange the authorization code for an access token.
	- `redirect_uri`: Redirect URI registered for the client, exactly as registered. It decides how the sign-in comes back and which tools can receive it (see [Redirect URIs](AUTH.md#redirect-uris-for-interactive-flows)).
- **Optional fields**:
	- `client_secret`: Client secret, when required by the authorization server.
	- `scope`: Space-separated list of scopes to request.
	- `code_challenge_method`: PKCE code challenge method. Accepted values: `S256` (SHA-256, recommended) or `plain`. If omitted, rq defaults to `S256`.
	- `use_state`: Whether to use the `state` parameter for CSRF protection.

This flow is designed to work with interactive authorization (via the VS Code extension or the MCP server). For non-interactive scenarios (for example, running the same `.rq` file from the CLI), you can provide a precomputed bearer token at runtime using the reserved variable `auth_token`; when present, rq will use this token directly instead of performing the interactive flow.

#### OAuth2 implicit

- **Type identifier**: `auth_type.oauth2_implicit`
- **Required fields**:
	- `client_id`: OAuth2 client identifier.
	- `authorization_url`: URL where the user authorizes the client and receives an access token directly.
	- `redirect_uri`: Redirect URI registered for the client, exactly as registered (see [Redirect URIs](AUTH.md#redirect-uris-for-interactive-flows)).
- **Optional fields**:
	- `scope`: Space-separated list of scopes to request.

This flow is also primarily intended for interactive use through the VS Code extension or the MCP server. As with the authorization code flow, if you provide `auth_token` as a runtime variable, rq will use that token directly and skip the interactive step, which is useful when you share the same authentication setup between VS Code (interactive) and CLI (non-interactive) use.

All auth types are validated at parse time: missing required fields, unexpected fields, or clearly invalid values (for example an empty bearer token) will cause rq to fail with a clear error before sending any request.

## Imports

As your rq files grow, it is often useful to split them into smaller, focused files: one with common variables and endpoints, others with domain-specific requests, and so on. The `import` statement lets you **reuse definitions across files** without copying them.

### Basic import

An import pulls in everything defined in another `.rq` file: requests, variables, environments, auth providers, and endpoints.

```
// base.rq
let user_id = "123";

auth my_auth(auth_type.bearer) {
  token: "{{api_token}}",
}
```

```
// main.rq
import "base";

let host = "http://localhost:8080";

[auth("my_auth")]
rq get("{{host}}/users/{{user_id}}");
```
In this example there are two files:

- `base.rq`, which defines shared pieces: the variable `user_id` and the auth provider `my_auth`.
- `main.rq`, which imports `base`, defines its own variable `host`, and declares a request that uses both `host` and the imported `user_id` and `my_auth`.

This makes it easy to keep shared configuration (hosts, common headers, auth providers, base endpoints, etc.) in one place, while keeping individual `.rq` files small and focused on a specific use case or API area.

### Import paths

The import path is resolved **relative to the current file**:

- You can import with an explicit extension: `import "shared.rq";`.
- Or rely on the implicit `.rq` extension: `import "shared";`.

In both cases rq will look for a file named `shared.rq` in the same directory as the importing file (or along the resolved relative path if you use subfolders).

Imports can be nested: if an imported file itself contains `import` statements, those files and their definitions will also be loaded and merged. Circular imports are not supported.

From the point of view of the language model, you can think of imports as **textually merging** the imported files into a single logical rq file before executing any requests, with duplicate definitions still subject to the usual validation rules (for example, duplicate request or auth names will cause errors).

{% endraw %}