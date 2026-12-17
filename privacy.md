---
title: Privacy policy
permalink: /privacy
nav_exclude: true
---

# Privacy policy

Last updated: December 17, 2026

This policy covers every part of rq: the `rq` command-line tool, the rq VS Code extension, the rq MCP server (`@rqlang/mcp`) and the Claude Code plugin that runs it.

## What rq does not collect

rq has no telemetry, analytics or crash reporting, and it has no servers of its own. The rq maintainers receive nothing about you, your machine, your `.rq` files or the requests you send.

## Where your data goes

rq sends an HTTP request only when you run one, and only to the address that request names, plus any address that server redirects it to, since rq follows redirects. What it sends is what your `.rq` files, environments, secrets and auth configuration define: the URL, headers, body and credentials. The response comes back to you and is not sent anywhere else.

Some auth configurations make rq contact the identity provider you configured, to obtain a token: OAuth2 token and authorization endpoints, and the browser sign-in page of an interactive flow.

How those services handle the data you send them is governed by their own policies, not this one.

## Credentials and secrets

rq reads secrets from the `.env` file next to your source and from your environment variables, at the moment a request needs them. It does not copy them anywhere else.

Tokens obtained through OAuth2 are kept as follows:

- The CLI keeps no token after the command ends.
- The VS Code extension stores tokens in VS Code's secret storage, which uses your operating system's credential store.
- The MCP server keeps tokens in memory only, until it stops.

With debug logging enabled (`-d` in the CLI, `rq.debugLogging` in the extension), the requests sent, including their headers, are written to the terminal or to the extension's output panel on your machine.

## AI assistants

When an AI assistant uses the rq MCP server, the requests it lists or runs and their responses are returned to that assistant. The assistant and the AI provider behind it handle that data under their own privacy policies.

## Installing and updating

Downloading rq from GitHub, the VS Code Marketplace, npm, Homebrew, Scoop or WinGet is subject to the privacy policy of the service you download from.

## Changes and contact

Changes to this policy are published on this page, with a new date above. For questions, open an issue at [github.com/rqlang/rq/issues](https://github.com/rqlang/rq/issues).
