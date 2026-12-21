# Architecture

This document records the invariants that keep `diaria` testable and
predictable. It is the long-form companion to `AGENTS.md`: before changing an
architectural boundary, check here and update this file if the rule genuinely
needs to change. Linted rules are marked below; the rest are review rules.

## Layers and dependency direction

```
main.rs (CLI boundary)
   └─ di.rs (composition root: constructs concrete adapters, returns commands)
        └─ commands/** (application orchestration; injected Box<dyn Trait> only)
             ├─ entry/**, manifest.rs, crypto.rs (domain: formats, versions, keys)
             └─ util/** (ports + adapters: fs, env, clock, git, terminal, UI)
```

| Area | Responsibility | Must not do |
| --- | --- | --- |
| `src/main.rs` | Parse clap args, dispatch to `Di::xxx().execute()`, print errors via `Display` | Contain business logic or construct adapters |
| `src/commands/**` | Orchestrate a subcommand through injected traits, format user-facing results | Direct OS I/O, process spawning, env/clock access, ad-hoc randomness (sanctioned crypto key generators excepted), printing, constructing concrete adapters |
| `src/entry/**`, `src/manifest.rs`, `src/crypto.rs` | Entry envelope/version codecs, manifest version rules, key derivation, raw vault bytes vs key semantics | Read free-form crypto parameters from disk, mutate an existing entry version codec |
| `src/util/**` | Port traits (all `#[mockall::automock]`) plus their production adapters | Leak concrete adapter details into command code |
| `src/di.rs` | The only production composition root; choose concrete adapters and wire `Command::new(...)` | Be bypassed by commands for production dependencies |

Tests bypass `di.rs` and pass mocks straight into `Command::new(...)`.

## Invariants (and how they are enforced)

1. **Dependency injection is the command boundary.**
   Every command field is `Box<dyn Trait>`, constructed through
   `Command::new(...)` and wired in `src/di.rs`. Commands never reference
   `Real*`, `System*`, `Terminal*`, `DiariaFsRepository`, or `FsKeyManager`.
   *Enforced by `tests/architecture.rs` (syn AST scan of production code,
   excluding `#[cfg(test)]` modules and non-code text).*

2. **Commands are pure orchestration.**
   Production code under `src/commands/**` must not call:
   - filesystem APIs (`std::fs`, `Path::exists`, etc.) — use `FileSystem` or the
     owning repository method (including `entries_dir()` for vault layout);
   - process/env APIs (`std::process`, `std::env`) — use `GitRunner` /
     `Environment`;
   - wall-clock APIs (`chrono::Local::now`, `Utc::now`, `SystemTime::now`,
     `Instant::now`) — use `Clock`;
   - randomness (`rand::*`) — keep it in `crypto` domain helpers or an injected
     port. Crypto key-material generation (`crypto::generate_random_bytes`,
     `version01::generate_keypair`) is the sanctioned domain exception commands
     may call directly; never call `rand` from a command;
   - print macros (`println!`, `eprintln!`, `print!`, `eprint!`) — use
     `UserOutput`.
   *Enforced by `clippy.toml` (`disallowed-methods` + `clippy::disallowed_methods`)
   as a best-effort boundary over common method paths; aliases, re-exports, and
   other entry points still rely on review. Adapters are the only places with
   narrow `#[allow(clippy::disallowed_methods, reason = "...")]` blocks.*

3. **Every side-effecting capability is behind a port.**
   Existing ports: `FileSystem`, `Environment`, `Clock`, `GitRunner`,
   `UserOutput`, `DialogueEditor`, `EntrySelector`, `PasswordService`,
   `DiariaEntryRepository`, `DiariaMetaRepository`, `DiariaKeyManager`.
   Port traits are object-safe, take `&self`, return owned (and `Zeroizing`
   where secret) data, and are `#[mockall::automock]`-generated. Real adapters
   own all direct I/O, terminal, process, environment, and wall-clock access.
   Vault layout details (`.git` presence, `entries/` naming and path,
   key/manifest files) belong to repository adapters, not commands:
   `DiariaMetaRepository` exposes `entries_dir()` and `git_sync_configured()`
   so commands never assemble vault paths themselves.

4. **Command shape and registration are fixed.**
   Each registered subcommand in `src/commands.rs` has a module containing
   `pub struct Command`, `pub fn new(...)`, `pub fn execute(...)`, and inline
   `#[cfg(test)] mod tests` with at least one `#[test]` function. It is
   re-exported as `Cmd<Name>`, has a `Di::<name>()` factory returning that
   alias, a `Commands::<Name>` variant, and a dispatch arm calling
   `Di::<name>()`. Register a new command in `src/commands.rs`, `src/di.rs`,
   and `src/main.rs`.
   *Shape, tests, and registration enforced by `tests/architecture.rs`.*

5. **Lint policy is deliberate.**
   `Cargo.toml` denies `unwrap_used`, `expect_used`, `panic`, `todo`,
   `unimplemented`, `dbg_macro`, `exit`, `indexing_slicing`, `as_conversions`,
   `print_stdout`, `print_stderr`, and shadowing lints. Every `#[allow(...)]`
   or `#[expect(...)]` must include `reason = "..."` (enforced by
   `clippy::allow_attributes_without_reason`). Suppressions are confined to:
   - test modules (for `unwrap`/`expect`/indexing assertions),
   - infrastructure adapters (narrow blocks around the one real OS call),
   - documented domain invariants (narrow with a why-reason).
   Module-level `#![allow(...)]` is forbidden in production command code
   (enforced by `tests/architecture.rs`).

6. **Format versioning is a single integer source of truth.**
   `manifest.toml` stores only `version`; crypto parameters and on-disk layout
   are implied by that version in code. `src/entry/mod.rs` owns the
   `MAGIC_TAG || version` envelope and dispatches to a per-version body codec.
   Never mutate an existing `versionNN.rs`; add a new module and match arm.
   *Not lintable; enforce by tests, format-compat fixtures, and review.*

7. **Raw storage vs key semantics stay separated.**
   Repository traits move raw bytes/files and own vault layout. `FsKeyManager`
   owns parsing, validation, and private-key decryption. Entry codecs own
   compression/encryption framing. Do not fold crypto/format rules into a
   command or repository adapter.

8. **Tests are mock-driven at command boundaries.**
   Set up `Mock*` expectations, call `Command::new(...).execute(...)`, and use
   `.withf(...)` for content assertions. A mock with no expectations asserts
   "must not be called". E2E tests drive the real binary via the `vault`
   fixture against an isolated `XDG_DATA_HOME`.

## Enforcement map

| Rule | Mechanism |
| --- | --- |
| No direct fs/env/process/clock/random method calls in generic code | `clippy.toml` `disallowed-methods` + `clippy::disallowed_methods = "deny"` in `Cargo.toml` (best-effort method-path coverage) |
| No stdout/stderr/unwrap/expect/panic/indexing/as casts | `[lints.clippy]` in `Cargo.toml` |
| Every lint suppression explains why | `allow_attributes_without_reason = "deny"` |
| Commands don't reference concrete adapters or add module-level inner attributes | `tests/architecture.rs` (syn AST over production code) |
| Every command has standard shape, real `#[test]` functions, and registration in `commands.rs`/`di.rs`/`main.rs` | `tests/architecture.rs` |
| Vault layout stays in repository adapters | `DiariaMetaRepository` port methods, adapter tests, review |
| Format/manifest compat and key security | Unit tests, `end_to_end/` fixtures, review |

## How to add things

### A command

1. Create `src/commands/<name>.rs` with `Command`, `new`, `execute`, and
   mock-driven `#[cfg(test)] mod tests`.
2. Register it in `src/commands.rs` and `src/main.rs` (`Commands` variant +
   dispatch arm).
3. Add a `Di::<name>()` factory in `src/di.rs`; wire every dependency there.
4. Add an e2e test in `end_to_end/test_<name>.py` using the `vault` fixture.

### A port/adapter

1. Add the trait with `#[mockall::automock]` in the appropriate `util`/`entry`
   module; keep it object-safe and `&self`-based.
2. Add a production adapter with a narrow
   `#[allow(clippy::disallowed_methods, reason = "...")]` only where it performs
   the real side effect.
3. Add a `Di::<port>()` factory and pass it to every command that needs it.
4. Add adapter unit tests where logic is non-trivial; command tests inject
   `Mock*`.

### A format version

1. Add `src/entry/versionNN.rs` implementing the body codec.
2. Add the new `VERSION` constant and a match arm in `src/entry/mod.rs`; never edit
   an older codec.
3. Bump `CURRENT_VERSION` in `src/manifest.rs` only when the manifest/format
   actually changes, and add compatibility fixtures/tests.

## Known architecture opportunities (not yet enforced)

These are deliberate next steps, not violations of the current rules:

- **Typed error hierarchy.** Commands and repository traits currently return
  `Box<dyn std::error::Error>` while domain modules define `thiserror` enums.
  Introduce per-layer typed errors (e.g. `CommandError`, `RepoError`) and
  convert to a boxed/opaque error only at the `main` boundary; this removes
  stringly errors and test downcasting.
- **Split ports from adapters physically.** Traits and `Real*`/`System*`
  implementations currently live side by side in `util/*.rs` and
  `entry/repository.rs`. Moving adapters to a dedicated `infra/`/`adapters/`
  module would let the architecture test enforce reference direction
  structurally instead of by adapter-name allowlist, and make it obvious that
  `di.rs` is the only production importer of concrete adapters.
- **Inject `Environment` into the vault repository.** `DiariaFsRepository`
  reads `XDG_DATA_HOME` directly for the relative-path warning; routing that
  through `Environment` makes base-directory resolution unit-testable.
- **Inject randomness/vault provisioning for `init`.** `init` calls the
  sanctioned crypto domain helpers `crypto::generate_random_bytes` and
  `version01::generate_keypair` directly. Extracting a domain
  `VaultProvisioner`/`KeyMaterial` service would make key generation
  deterministic under a fake port and keep `init` purely orchestration, but
  the direct crypto-helper calls are an accepted domain exception today.
- **Route global console/UI state through ports.** `stats` toggles
  `console::set_colors_enabled` globally; a display/console configuration port
  or output formatter would keep rendering testable without process-global state.
- **Share a repository instance in `Di`.** `entry_repo()` and `meta_repo()`
  each construct a fresh `DiariaFsRepository`; harmless while stateless, but a
  shared handle/context is safer once stateful adapters (e.g. SQLite index)
  arrive.
- **Atomic entry writes / recovery-on-save-failure.** See
  `docs/design/add-entry-recovery.md`; keep the recovery write behind the
  repository trait so it stays unit-testable.
- **Index crate design.** When the workspace/index crate lands per
  `docs/design/indexing-and-search.md`, follow the same DI style: inject
  `EntityExtractor`, `SemanticContext`, and writer traits; keep the ML stack
  behind adapters and out of command logic.
