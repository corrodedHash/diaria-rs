# Architecture

This document is the single normative source for `diaria`'s architecture rules.
It records the invariants that keep `diaria` testable and predictable. Before
changing an architectural boundary, check here and update this file if the rule
genuinely needs to change. Linted rules are marked below; the rest are enforced
by compiler visibility, tests, or review.

## Layers and dependency direction

```
main.rs (CLI boundary)
   └─ di.rs (composition root; privately owns di/adapters/**)
        └─ commands/** (application orchestration; injected Box<dyn Trait> only)
             ├─ entry/**, manifest.rs, crypto.rs (domain: formats, versions, keys, ports)
             └─ util/** (ports: traits + shared port types)
```

| Area | Responsibility | Must not do |
| --- | --- | --- |
| `src/main.rs` | Parse clap args, dispatch to `Di::xxx().execute()`, print errors via `Display` | Contain business logic or construct adapters |
| `src/di.rs` | The only production composition root; privately import concrete adapters and wire `Command::new(...)`; expose command factories only | Expose adapter types or be bypassed by commands for production dependencies |
| `src/di/adapters/**` | Concrete adapter implementations (`Real*`, `System*`, `Terminal*`, `DiariaFsRepository`, `FsKeyManager`); own all direct OS, filesystem, process, environment, clock, and terminal access | Be visible outside `di` or be referenced by commands |
| `src/commands/**` | Orchestrate a subcommand through injected traits, format user-facing results | Direct OS I/O, process spawning, env/clock access, ad-hoc randomness (sanctioned crypto key generators excepted), printing, constructing concrete adapters |
| `src/entry/**`, `src/manifest.rs`, `src/crypto.rs` | Entry envelope/version codecs, manifest version rules, key derivation, raw vault bytes vs key semantics, repository/key-manager ports | Read free-form crypto parameters from disk, mutate an existing entry version codec, contain concrete adapters |
| `src/util/**` | Port traits (all `#[mockall::automock]`) plus shared port types/constants | Contain concrete adapters or leak concrete adapter details into command code |

The `src/di/adapters/` module is private to `di`: `src/di.rs` declares
`mod adapters;`, so commands and other siblings cannot name a concrete adapter.
Only `src/di.rs` imports concrete implementations from it.

Tests bypass `di.rs` and pass mocks straight into `Command::new(...)`.

## Invariants (and how they are enforced)

1. **Dependency injection is the command boundary.**
   Every command field is `Box<dyn Trait>`, constructed through
   `Command::new(...)` and wired in `src/di.rs`. Commands never reference
   `Real*`, `System*`, `Terminal*`, `DiariaFsRepository`, or `FsKeyManager`;
   those types live behind the private `di::adapters` module.
   *Enforced by Rust module privacy (a reference from a command fails to
   compile) and review.*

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
   other entry points still rely on review. Adapters under `src/di/adapters/`
   are the only places with narrow
   `#[allow(clippy::disallowed_methods, reason = "...")]` blocks.*

3. **Every side-effecting capability is behind a port.**
   Existing ports: `FileSystem`, `Environment`, `Clock`, `GitRunner`,
   `UserOutput`, `DialogueEditor`, `EntrySelector`, `PasswordService`,
   `DiariaEntryRepository`, `DiariaMetaRepository`, `DiariaKeyManager`.
   Port traits live in `src/util/**` / `src/entry/**`, are object-safe, take
   `&self`, return owned (and `Zeroizing` where secret) data, and are
   `#[mockall::automock]`-generated. Concrete adapters live in
   `src/di/adapters/**` and own all direct I/O, terminal, process, environment,
   and wall-clock access. Vault layout details (`.git` presence, `entries/`
   naming and path, key/manifest files) belong to repository adapters, not
   commands: `DiariaMetaRepository` exposes `entries_dir()` and
   `git_sync_configured()` so commands never assemble vault paths themselves.

4. **Command shape and registration are fixed conventions.**
   Each registered subcommand in `src/commands.rs` has a module containing
   `pub struct Command`, `pub fn new(...)`, `pub fn execute(...)`, and inline
   `#[cfg(test)] mod tests` with at least one `#[test]` function. It is
   re-exported as `Cmd<Name>`, has a `Di::<name>()` factory returning that
   alias, a `Commands::<Name>` variant, and a dispatch arm calling
   `Di::<name>()`. Register a new command in `src/commands.rs`, `src/di.rs`,
   and `src/main.rs`.
   *Enforced by unit/e2e tests and review.*

5. **Lint policy is deliberate.**
   `Cargo.toml` denies `unwrap_used`, `expect_used`, `panic`, `todo`,
   `unimplemented`, `dbg_macro`, `exit`, `indexing_slicing`, `as_conversions`,
   `print_stdout`, `print_stderr`, and shadowing lints. Every `#[allow(...)]`
   or `#[expect(...)]` must include `reason = "..."` (enforced by
   `clippy::allow_attributes_without_reason`). Suppressions are confined to:
   - test modules (for `unwrap`/`expect`/indexing assertions),
   - infrastructure adapters (narrow blocks around the one real OS call),
   - documented domain invariants (narrow with a why-reason).
   Module-level `#![allow(...)]` is not acceptable in production command code
   (review); put test allowances inside `mod tests`.

6. **Format versioning is a single integer source of truth.**
   `manifest.toml` stores only `version`; crypto parameters and on-disk layout
   are implied by that version in code. `src/entry/mod.rs` owns the
   `MAGIC_TAG || version` envelope and dispatches to a per-version body codec.
   Never mutate an existing `versionNN.rs`; add a new module and match arm.
   *Not lintable; enforce by tests, format-compat fixtures, and review.*

7. **Raw storage vs key semantics stay separated.**
   Repository traits move raw bytes/files and own vault layout. `FsKeyManager`
   (in `di::adapters`) owns parsing, validation, and private-key decryption.
   Entry codecs own compression/encryption framing. Do not fold crypto/format
   rules into a command or repository adapter.

8. **Tests are mock-driven at command boundaries.**
   Set up `Mock*` expectations, call `Command::new(...).execute(...)`, and use
   `.withf(...)` for content assertions. A mock with no expectations asserts
   "must not be called". E2E tests drive the real binary via the `vault`
   fixture against an isolated `XDG_DATA_HOME`.

## Enforcement map

| Rule | Mechanism |
| --- | --- |
| No direct fs/env/process/clock/random method calls in generic code | `clippy.toml` `disallowed-methods` + `clippy::disallowed_methods = "deny"` in `Cargo.toml` (best-effort method-path coverage; review for aliases/re-exports) |
| No stdout/stderr/unwrap/expect/panic/indexing/as casts | `[lints.clippy]` in `Cargo.toml` |
| Every lint suppression explains why | `allow_attributes_without_reason = "deny"` |
| Commands cannot reference concrete adapters | Rust module privacy: concrete adapters live in the private `di::adapters` module; only `src/di.rs` imports them |
| No module-level allow attributes in production command code | Review (keep test allowances inside `mod tests`) |
| Command shape, unit tests, and registration in `commands.rs`/`di.rs`/`main.rs` | Unit tests, end-to-end tests, review |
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
2. Add a production adapter in `src/di/adapters/<name>.rs` with a narrow
   `#[allow(clippy::disallowed_methods, reason = "...")]` only where it performs
   the real side effect.
3. Re-export the adapter privately from `src/di/adapters/mod.rs` with
   `pub(super)` and keep `mod adapters;` private in `src/di.rs`.
4. Add a `Di::<port>()` factory and pass it to every command that needs it;
   `src/di.rs` is the only production importer of concrete adapters.
5. Add adapter unit tests beside the implementation where logic is
   non-trivial; command tests inject `Mock*`.

### A format version

1. Add `src/entry/versionNN.rs` implementing the body codec.
2. Add the new `VERSION` constant and a match arm in `src/entry/mod.rs`; never edit
   an older codec.
3. Bump `CURRENT_VERSION` in `src/manifest.rs` only when the manifest/format
   actually changes, and add compatibility fixtures/tests.
