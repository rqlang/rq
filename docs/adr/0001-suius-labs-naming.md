# ADR 0001: Which names move to the Suius Labs brand

- Status: Accepted
- Date: 2026-12-17
- Milestone: Umbrella migration

## Context

rq moves under the Suius Labs brand and the `suius-labs` GitHub organization. Its names live in two kinds of places:

- **Where it is published from**: the GitHub organization, the publisher display names, the copyright holder.
- **How users install and refer to it**: extension, package and manifest identifiers, the domain and the install commands built from them.

Several registries cannot rename or transfer an identifier:

- A VS Code Marketplace extension cannot move to another publisher. Republishing under a new one starts with zero installs, ratings and reviews, and the old extension has to be deprecated so users migrate by hand.
- An npm package cannot be renamed; a new name is a new package and the old one only gets a deprecation notice.
- A new winget `PackageIdentifier` is a new package: `winget upgrade` does not move existing installs to it.

Renaming these identifiers would cost users their updates and the project its history, for no functional gain.

## Decision

The brand moves at the **organization level**. **Product identifiers stay.**

### Moves to Suius Labs

| Surface | From | To |
|---|---|---|
| GitHub organization | `rqlang` | `suius-labs` (repositories transferred, never recreated under `rqlang`) |
| Repository URLs (`repository`, `bugs`, `homepage`, docs links) | `github.com/rqlang/...` | `github.com/suius-labs/...` |
| Marketplace publisher **display name** of `rq-lang` | current display name | Suius Labs |
| winget `Publisher`, `PublisherUrl`, `PublisherSupportUrl` | `rqlang`, `github.com/rqlang` | `Suius Labs`, Suius Labs URL, `github.com/suius-labs/rq/issues` |
| Homebrew tap and Scoop bucket repositories | `rqlang/homebrew-tap`, `rqlang/scoop-bucket` | `suius-labs/homebrew-tap`, `suius-labs/scoop-bucket` |
| Claude plugin marketplace repository | `rqlang/claude-plugin` | `suius-labs/claude-plugin` |
| Website footer and `README.md` | — | "by Suius Labs" |
| Package author metadata (`Cargo.toml` `authors`, `package.json` `author`) | not set | Suius Labs |
| Claude plugin `author.name` (`plugin.json`) and marketplace `owner.name` (`marketplace.json`) | `rqlang` | Suius Labs |

The owner segment of install commands follows the repository (`brew install suius-labs/tap/rqlang`, `/plugin install rqlang --marketplace suius-labs/claude-plugin`); the product name in them does not change. GitHub redirects keep the old commands working after the transfer.

The Homebrew tap moves with a `tap_migrations.json` that points `rqlang` at `suius-labs/tap`, so a user who already tapped `rqlang/tap` is migrated instead of ending up with two taps that both provide `rqlang`.

Build provenance attestations record the repository that built each asset. Releases built before the transfer verify with `gh attestation verify <asset> --repo rqlang/rq`, releases built after it with `--repo suius-labs/rq`. The verify commands in `docs/INSTALLATION.md` and `.github/workflows/README.md` move to `suius-labs/rq` and say which releases still need `rqlang/rq`.

### Stays as it is

| Identifier | Value |
|---|---|
| VS Code extension | `rq-lang.rq-language` (`publisher` and `name` in `package.json`) |
| npm package | `@rqlang/mcp` |
| MCP Registry server name | `com.rqlang/mcp` (domain namespace, survives organization moves) |
| winget package | `rqlang.rq` |
| Homebrew formula | `rqlang` |
| Scoop manifest | `rqlang` |
| Claude Code plugin | `rqlang` |
| Claude plugin marketplace name | `rqlang` (part of the installed id `rqlang@rqlang`) |
| Domain | `rqlang.com` |
| Binary, crates and language | `rq`, `rq-lib`, `rq-wasm`, rqlang, `.rq` |

### Decided separately

- **Copyright holder in `LICENSE` and notices**: changes to Suius Labs only if the rights actually move to that legal entity.
- **Windows code-signing subject**: changes only with a certificate issued to the Suius Labs legal entity, accepting that SmartScreen reputation starts again.

## Consequences

- Existing users keep receiving updates through every channel without reinstalling, provided the publishing credentials bound to the `rqlang` owner move first: the npm trusted publisher on `@rqlang/mcp` points at `suius-labs/rq` (#313), and the tap, bucket and plugin tokens are issued again for the `suius-labs` owner (#312).
- `rqlang.com` keeps serving the site only if the domain is verified in `suius-labs` and the GitHub Pages custom domain is confirmed after the transfer (#317).
- Marketplace installs, ratings and reviews, and npm download history, are kept.
- The product keeps an `rqlang` identity next to the Suius Labs brand; the brand appears as the publisher, not in the identifiers.
- The `rqlang` organization must stay in place (archived, not deleted) and its names must never be reused, or GitHub redirects to the transferred repositories break.
- Every other issue in the milestone follows these tables: a change to an identifier in "Stays as it is" needs a new ADR that supersedes this one.
