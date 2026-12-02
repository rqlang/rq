---
layout: default
title: VS Code Extension
nav_order: 7
---

{% raw %}

# VS Code Extension

The rq VS Code extension provides first-class support for editing and running `.rq` files directly from the editor. It is the most convenient way to explore the language, iterate on requests, and use interactive authentication flows.

This page is the reference list of what the extension shows and does, one section per feature. For the language itself, see the [Language Definition](./LANGUAGE_DEFINITION.md).

The extension runs rq's own parser, analyzer and request pipeline in-process, so a file means the same thing in the editor as on the [CLI](CLI.md): the same requests are found, the same errors are reported and the same request is sent.

## Editing

### Syntax highlighting

`.rq` files are highlighted by a TextMate grammar: keywords (`let`, `rq`, `ep`, `env`, `auth`, `import`), HTTP methods, attributes, strings, interpolations and comments.

### Diagnostics

Parse and semantic errors (missing braces, invalid attributes, unknown auth fields, duplicate identifiers, unresolved variables, …) appear in the **Problems** panel and as squiggles in the editor, with the line and column of the offending token.

- The whole workspace folder is checked, not only the open file, as `rq check` does. Unsaved edits are checked as you type, about a second after you stop.
- The check uses the environment selected in the [Request Explorer](#environment-selection) and runs again when it changes. A variable defined only inside some `env` blocks is reported as unresolved until one of those environments is selected; that is expected.
- A `[ui.view]` template that is missing or outside the opened folder is reported here too.

### Idiom linting

Beyond parse and semantic errors, the extension runs rq's idiom and style rules over the `.rq` files you have open and reports them in the Problems panel as **warnings**, so they never get confused with real syntax errors.

Each finding carries the rule that produced it (`empty_url_string`, `duplicated_ep_config`, `manual_auth_header`, … — see [Lint Rules](LINT_RULES.md) for the full list) and, where the fix is mechanical, a suggested rewrite appended to the message. Filter them in the Problems panel by the `rq lint` source.

Rules are workspace-aware: an endpoint that duplicates a query string or an auth provider already declared by a sibling `.rq` file is flagged even when that sibling is not open. Unsaved edits are linted as you type — the linter sees the buffer, not the file on disk.

To keep a single finding, put `// rq-lint-ignore <rule>` on the line above the statement or at the end of the offending line, or `// rq-lint-ignore-file <rule>` anywhere in the file; an optional reason follows a `:`. See [Suppressing lint findings](LANGUAGE_DEFINITION.md#suppressing-lint-findings). The [quick fixes](#quick-fixes) write these comments for you.

Set `rq.lint.enabled` to `false` to turn the warnings off; parse and semantic errors are unaffected. The change applies at once, without reloading the window.

### Quick fixes

A lint warning offers code actions through **Quick Fix…**, the light bulb, or `Cmd+.` / `Ctrl+.`:

- **Suppress `<rule>` on this line**, **for this statement** or **for this file** writes the `rq-lint-ignore` comment, adding the rule to an existing comment when there is one. `hardcoded_secret` is never offered for a whole file.
- An `unused_lint_suppression` finding offers **Remove unused suppression** instead.
- An `invalid_lint_suppression` finding has no quick fix: correct the rule name by hand.

Parse and semantic errors have no quick fixes.

### Autocomplete

Suggestions follow the context of the cursor:

- **Templates** for new statements: `rq …`, `ep …`, `ep crud`, `env …`, and one `auth` template per auth type, with its required fields.
- **Attributes**: the attribute names valid on the statement below (`method`, `timeout`, `auth`, `required`, `doc.description`, `confirm`, `output` and `ui.view` on requests; `timeout`, `auth`, `doc.description`, `confirm` and `output` on endpoints; `confirm` and `ui.color` on environments), then their values: HTTP methods inside `method(...)`, declared auth providers inside `auth("...")`, palette colors inside `ui.color(...)`.
- **Parameters**: named parameters of `rq` (`url`, `headers`, `body`) and `ep` (`url`, `headers`, `qs`).
- **Values**: variables already declared in the file, its imports and the selected environment; `${` and `$[` for JSON bodies and header dictionaries; common HTTP header names inside `$[...]`.
- **Built-in functions**: `random.guid`, `datetime.now`, `io.read_file` and `io.read_json`.
- **Auth fields**: inside an `auth` block, only the fields of its `auth_type`.
- **Endpoint templates**: endpoint names after `ep name<`.
- **Imports**: other `.rq` files of the workspace after `import "`.

### Signature help

Typing `(` or `,` shows the parameters of the call being written and highlights the current one:

- `rq name(url, headers?, body?)`, `ep name(url, headers?, qs?)` and `auth name(auth_type)`.
- `io.read_file(path: string)`, `io.read_json(path: string)` and `datetime.now(format?: string)`.

### Hover

Hovering shows a summary without leaving the file:

- **Declarations** of `rq`, `ep`, `env` and `auth`: what the statement defines; for `auth`, the fields of its type.
- **Variables**: the value they resolve to in the selected environment and where it comes from, or that the value is required at run time.
- **Attributes**, **built-in functions** and **import** paths: what they do or which file they load.

### Go to definition

`F12`, or right-click → **Go to Definition**, jumps to:

- the declaration of a variable — its `let`, the `env` block that sets it in the selected environment, or the `[required(...)]` attribute that asks for it — across imported files;
- the template endpoint named in `ep name<template>`.

### Find references

`Shift+F12`, or right-click → **Find All References**, lists every use of a variable across the workspace, or every endpoint that extends a template when the cursor is on the name inside `<...>`.

### Rename

`F2`, or right-click → **Rename Symbol**:

- **Variables** are renamed in every file that uses them. A variable that a request shares with its endpoint cannot be renamed from inside that request alone; the rename is refused with a message saying why.
- **Endpoints** are renamed in their declaration and in every `<name>` that extends them.
- **Requests** are renamed in their declaration.

The new name must be a valid identifier (`[a-zA-Z_][a-zA-Z0-9_-]*`).

### Format document

**Format Document** (`Shift+Alt+F` on Windows/Linux, `Shift+Option+F` on macOS) formats the current `.rq` file with rq's formatter. It only changes whitespace, never the content of strings or comments.

## Request Explorer

The **Requests** view in the rq Activity Bar container lists every request of the opened folder. Which files are read follows the same rules as the CLI, including `.rqignore` (see [Which files rq reads](./CLI.md#which-files-rq-reads)).

### Browsing requests

- Requests are grouped by folder, then by endpoint: a request inside `ep users` appears as `list` under a `users` node.
- Hovering a request shows its full name, its [`doc.description`](LANGUAGE_DEFINITION.md#docdescription-attribute) and its file; a request that comes from an imported file also shows **Declared in:** with the file that declares it. Hovering an endpoint shows its own description.
- Clicking a request, or **Open Request File** in its context menu, opens the file that declares it at the request. Clicking an endpoint opens its declaration.
- Folders and endpoints keep the expanded or collapsed state you leave them in, also after reloading the window. **Collapse All** in the view title collapses everything.
- When a file fails to parse, a **Parse Errors (n)** node at the top lists the errors in its tooltip; the requests of the other files are still listed.

### Refreshing

The view follows the workspace on its own: creating, editing, deleting or renaming a `.rq` file, or a folder that contains one, refreshes it within a moment, and so does showing the view again after it was hidden. The **Refresh** button in the view title reloads it on demand. Requests are read from the saved files, so an unsaved edit shows up once it is saved.

### Environment selection

![Use environment selector](./media/environment.png)

- The **Environment** row at the top shows the selected environment; the environment button in the view title, or **RQ: Select Environment**, picks another one or **None**.
- The selected environment applies to every request run from the explorer, to [diagnostics](#diagnostics), hover and go to definition, and is resolved with the rules described in [Environments](./LANGUAGE_DEFINITION.md#environments).
- The choice is remembered per workspace. If the remembered environment no longer exists, the row shows it as **(not found)** and a warning asks you to select another one.

### Environment color

An environment marked with `[ui.color(...)]` (see [Marking an environment with a color](LANGUAGE_DEFINITION.md#marking-an-environment-with-a-color)) is painted with that color, both its name and its icon, in the **Environment** row of the Request Explorer while it is selected, so an environment such as `production` is hard to miss:

```
[ui.color(red)]
env production {
  api_url: "https://api.com",
}
```

Each palette color follows the active theme. To change the exact shade, override `rq.environment.red`, `rq.environment.orange`, `rq.environment.yellow`, `rq.environment.green`, `rq.environment.blue` or `rq.environment.purple` in `workbench.colorCustomizations`.

### Running a request

The **Run** button next to a request sends it with the selected environment. Running reads the saved `.rq` files, as the CLI does: save your edits before running them.

While it runs, the request shows a spinner, a **Running request: `<name>`** notification shows progress, and the result opens in the [response panel](#response-panel). Only one request runs at a time: starting another one while a request is running shows a warning instead.

### Running with variables

The **Run with Variables** button asks for variables before running:

- Each prompt takes one `variable=value` pair (for example `user_id=123`). Leave the prompt empty to stop and run.
- Values are passed as run-time variables, which take precedence over every other definition (see [Variables](LANGUAGE_DEFINITION.md#variables)). A variable declared [`protected`](LANGUAGE_DEFINITION.md#protected-variables) cannot be overridden and fails the run.
- Double quotes are not allowed in names or values.

### Required variables

If a request declares one or more `[required(var_name)]` attributes (see [Language Definition — `required` attribute](LANGUAGE_DEFINITION.md#required-attribute)), the extension checks for missing required variables **before** execution. For each missing variable, an input prompt appears so you can supply the value inline — no need to use "Run with Variables" separately. If you cancel any prompt, the execution is aborted.

### Requests that need confirmation

A request marked `[confirm]` — on the request, its endpoint or the selected environment (see [`confirm` attribute](LANGUAGE_DEFINITION.md#confirm-attribute)) — opens a modal dialog such as *Run DELETE https://api.example.com/users/1 against the 'production' environment?* before it is sent. Only **Run** sends it; closing the dialog cancels the run. It asks every time, **Run Again** included. Unmarked requests run without asking, whatever their method.

### Cancelling a running request

A running request can be stopped from any of these places:

- the **Cancel Running Request** (stop) button that replaces **Run** next to the request in the explorer;
- **Cancel** on the progress notification;
- the **Cancel** button that replaces **Run Again** in its results tab;
- **RQ: Cancel Running Request** in the Command Palette.

Cancelling also stops an interactive sign-in that is waiting. The request is abandoned without opening an error, and the **RQ** output channel notes that it was cancelled.

## Configuration view

The **Configuration** view, below **Requests** and collapsed by default, lists what the workspace declares besides requests:

- **Environments**: every `env` of the workspace.
- **Auth**: every `auth` provider, with its auth type next to the name.

Clicking an entry opens the file that declares it at the declaration. The view refreshes on its own when `.rq` files change, like the Request Explorer, and the **Refresh** button in its title reloads it on demand.

## Response panel

After a request runs, its results tab shows:

- the request name, method and URL, with a button to copy the URL;
- the status code, colored by class, and how long the request took;
- the request headers and the response headers, each in a collapsible section, with a button to copy one header or all of them;
- the body: JSON as a tree you can expand and collapse, HTML as a sandboxed **Preview** with its **Source** next to it, anything else as text. **Copy** copies the body.

**Run Again** sends the same request again in the same tab; while it runs, it turns into **Cancel**.

### Result tabs

The `rq.results.tabMode` setting chooses which tab a result opens in:

| Value | Behavior |
|---|---|
| `single` (default) | Every request reuses one results tab. |
| `perRequest` | Each request gets its own tab, named `RQ: <request>`; running it again reuses that tab. Requests with the same name in different files get separate tabs. |
| `perExecution` | Every run from the explorer opens a new tab, named `RQ: <request> (<time>)`, so earlier results stay open. |

In every mode, **Run Again** and **Copy** act on the request and body shown in the tab they are clicked in, and **Run Again** refreshes that same tab. **Run Again** keeps the variables entered for that request but uses the environment selected in the explorer now, not the one of the original run. A change to the setting applies from the next run.

### Binary and saved bodies

- A binary body, such as an image, a PDF or an archive, is saved to a file instead of being shown, under the same rules as the [CLI](CLI.md#rq-request-run). The panel shows its media type, size and path, with **Open**, which opens it in VS Code (images and PDFs in their viewers), and **Reveal in file explorer**; **Copy** copies the path. If the file cannot be written, the panel says why and still shows the rest of the response. The files are kept in the extension's storage folder for the workspace and deleted the next time the extension starts; with no folder open, the storage is shared by every window, so only the downloads older than a day are deleted.
- A request with an [`output`](LANGUAGE_DEFINITION.md#output-attribute) attribute writes its body, text or binary, to that file, and an endpoint's `output` folder takes the binary bodies of its requests instead of the storage folder, with the same rules as the CLI. The panel shows the file as above (`Body` for a text body); these files are the user's and the extension never deletes them. When the body is not written there (a response that is not `2xx`, one without a body, or a path outside the opened folder), the panel shows the response as usual with a note saying why.

### Errors

A request that fails before a response arrives — a network failure, a timeout, an unresolved variable, a rejected sign-in — opens an **Error** in its results tab: the request name, method, URL and headers as far as they could be resolved, the error message, and **Run Again**. The same error is also written to the **RQ** output channel. An HTTP error status such as `404` or `500` is a response, not an error: it is shown like any other.

### Response views

A request marked with [`ui.view`](LANGUAGE_DEFINITION.md#uiview-attribute) is presented through an HTML template that picks the fields it needs from the JSON response and lays them out:

```
ep orders("{{base_url}}/orders") {
  [ui.view("views/orders.html")]
  rq list();
}
```

`views/orders.html`, next to the `.rq` file:

```html
<h2>{{ body.items | size }} orders</h2>
<table>
  <thead><tr><th>Id</th><th>Customer</th><th>Total</th></tr></thead>
  <tbody>
  {% for order in body.items %}
    <tr><td>{{ order.id }}</td><td>{{ order.customer.name }}</td><td>{{ order.total }}</td></tr>
  {% endfor %}
  </tbody>
</table>
```

- **Template language.** Write only the fragment that goes in the page, without `<!DOCTYPE>`, `<html>`, `<head>` or `<body>`: the extension wraps it in its own document. Plain HTML with [LiquidJS](https://liquidjs.com/tutorials/intro-to-liquid.html) tags (`{% for %}`, `{% if %}`, `{% assign %}`…) and [filters](https://liquidjs.com/filters/overview.html) (`size`, `date`, `round`, `join`…). An unknown filter is an error. A view cannot include other templates: `include`, `render` and `layout` fail.
- **What a template sees.**

  | Name | Value |
  |---|---|
  | `body` | The JSON body, parsed |
  | `status` | The status code |
  | `headers` | The response headers, with lowercase names: `headers["content-type"]` |
  | `request` | `name`, `method` and `url` of the request that was sent |

  Variables, environments and secrets are not available, so a view never shows a secret. A field that does not exist renders as empty.
- **Escaping.** Every `{{ … }}` is [HTML-escaped](https://liquidjs.com/tutorials/escaping.html), so markup coming from the response is shown as text and never interpreted. The `raw` filter, which would skip that, is not available: a template that uses it fails with *undefined filter: raw*.
- **Styles.** Views use [Pico CSS](https://picocss.com/docs/classless) in its classless version: plain `<h2>`, `<table>`, `<dl>`, `<code>`, `<article>` or `<details>` are styled without classes, in light or dark following the VS Code theme. A template can add its own `<style>`.
- **Where it shows.** The panel opens on a **View** tab, with the usual body one click away on **Body**. Saving the template, or switching the VS Code theme, renders the last response again in the **View** tab without sending the request; a panel whose request is running is left until the run ends. A template open in the editor is used as it is there, even before it is saved.
- **When it applies.** Only to a `2xx` response with a JSON body that was received in full, also when [`output`](LANGUAGE_DEFINITION.md#output-attribute) wrote that body to a file. Any other response is shown as usual, with a note such as *View not applied: the response status is 404*.
- **Errors.** A template that does not compile or fails while rendering is shown in the **View** tab with the message and an **Open view** button that opens the template at the line of the error. A view that is missing or outside the opened folder is shown there too, without the button, and is also reported in the Problems panel, as `rq check` does.
- **Restrictions.** A view runs no scripts and loads nothing from the network: remote images, stylesheets and fonts are blocked, only `data:` images are shown, and links do not navigate. In a workspace that is not trusted, views are not rendered.
- The CLI and the MCP server do not render views: they print and return the response as usual.

## AI assistance (MCP server)

The extension bundles `rq-mcp`, an [MCP](https://modelcontextprotocol.io) server that lets Copilot Chat — and any other MCP-aware chat in VS Code — author `.rq` files against rq's own parser, analyzer and linter, and run the requests the workspace already has, asking you before any write. Ask *"show me all the users"* and it finds the request and sends it; chain several into a skill and a multi-step procedure becomes one sentence. It is registered automatically on activation as the **rq** server, with nothing to install or configure. The same server is published to npm as `@rqlang/mcp` for assistants outside VS Code.

- [AI-Assisted Authoring](AI_ASSISTED_AUTHORING.md) — a ten-minute tutorial: write a suite (from scratch or from an OpenAPI spec), run it from the chat and chain it into procedures
- [MCP Server](MCP_SERVER.md) — the tools it exposes, the style rules it enforces, and how it is launched

## Interactive OAuth authentication

When you run a request that uses an `oauth2_authorization_code` or `oauth2_implicit` auth provider, the extension signs you in:

- It opens the provider's login page in your browser and waits for the redirect.
- It passes the token it obtains to rq, which applies it to the request exactly as the CLI would.
- It caches the token in VS Code's secret storage and reuses it in later runs until it expires; an expired token with a refresh token is refreshed without a new login.

Supported flows:

- **OAuth2 Implicit**
- **OAuth2 Authorization Code with PKCE**

### Redirect handling

The extension selects the handling strategy from the `redirect_uri` configured in your auth `fields`. `redirect_uri` is required and must match the address registered with your provider; see [Redirect URIs](./AUTH.md#redirect-uris-for-interactive-flows) for which one to register.

1.  **VS Code URI Handler (`vscode://...`)**

	Set `redirect_uri: "vscode://rq-lang.rq-language/oauth-callback"`.

	- **When to use it**: This URI instructs the identity provider to redirect control directly back to the RQ extension. It needs no copy-pasting and works across local setups, WSL, SSH remotes, and Codespaces without opening local ports. The MCP server cannot receive it, so an auth that assistants also run needs a localhost address instead.

	- **Process**:
		1. Extension opens your browser for login.
		2. After login, the browser asks to "Open Visual Studio Code".
		3. VS Code catches the callback automatically.
		4. The token is retrieved without manual copy-pasting.

2.  **Localhost Server (`http://localhost:...`)**

	Use this if your matching provider supports `localhost` redirects but not custom protocols.

	- **Example**: `http://localhost:3000/callback`
	- **Process**:
		1. Extension temporarily starts a local HTTP server on the specified port.
		2. Extension opens your browser for login.
		3. After login, the browser redirects to your localhost port.
		4. The local server captures the code/token and shows a success page.
		5. The extension stops the server and proceeds.

3.  **Manual / Custom URLs**

	Use this as a fallback for any other URL (e.g., production callbacks).

	- **Example**: `https://my-api.com/auth/callback`
	- **Process**:
		1. Extension opens your browser for login.
		2. You complete the login flow until you land on the final redirect page.
		3. VS Code shows an input box asking for the full URL.
		4. You copy the URL from your browser's address bar and paste it into VS Code.
		5. The extension parses the code/token from the pasted URL.

These flows are designed to work hand in hand with the language-level auth configuration described in [Auth](./LANGUAGE_DEFINITION.md#auth).

### Token commands

- **RQ: Get OAuth2 Token** runs the sign-in without sending a request. It asks for an environment (when the workspace has any) and for one of the workspace's `oauth2_authorization_code` or `oauth2_implicit` providers, then offers **Copy Token**.
- **RQ: Clear OAuth2 Cache** deletes the cached tokens, so the next run signs in again.

## Debug logging

Enable `rq.debugLogging` in VS Code settings (**Code → Settings → Settings**, search for `rq debug`) to write detailed request and authentication traces to the **RQ** output channel.

With debug logging on, the output channel shows step-by-step auth flow events and the rq library trace, shown with an `[rq]` prefix: the files parsed for each operation, the environments and secret sources used (secrets by name only), where each variable comes from, OAuth2 token requests, each request sent with its headers and body, and the status and headers of each response. It is the same trace the CLI prints with `-d`, and it changes as soon as the setting is toggled, without reloading the window. This is the fastest way to diagnose auth misconfigurations, unexpected token errors, and scope issues.

To view the output: **View → Output**, then select **RQ** from the dropdown.

The trace masks values as the CLI does: a header whose name contains `authorization`, `cookie`, `token`, `secret`, `key` or `password` is shown as `***`, and so are bearer tokens and JSON fields such as `password` or `access_token`. A secret anywhere else, such as a header named `X-Signature`, is written in full: disable `rq.debugLogging` when not actively debugging, and review its output before sharing it.

## Settings

| Setting | Default | Effect |
|---|---|---|
| `rq.lint.enabled` | `true` | Show [idiom lint](#idiom-linting) warnings. |
| `rq.results.tabMode` | `single` | Which tab a result opens in, see [Result tabs](#result-tabs). |
| `rq.debugLogging` | `false` | Write request, auth and library traces to the **RQ** output channel, see [Debug logging](#debug-logging). |

The colors `rq.environment.red`, `rq.environment.orange`, `rq.environment.yellow`, `rq.environment.green`, `rq.environment.blue` and `rq.environment.purple` can be overridden in `workbench.colorCustomizations`, see [Environment color](#environment-color).

{% endraw %}
