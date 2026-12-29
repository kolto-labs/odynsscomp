# AGENTS.md

## Verification and evidence in responses

- Verify changes before reporting them as complete. Run the relevant build,
  checks, or targeted reproduction. Choose a check that could disprove the
  claim you are making. Report failed, skipped, and blocked checks explicitly.
- For changes or investigations involving emitted NCS, compile the baseline
  and the candidate with the same game target, routine table, include inputs,
  and compiler options. For control-flow cleanup, compile separate fixtures for
  `switch`/`case`, a flat `if`/`else if` chain, and nested
  `if`/`else { if ... }` blocks. Keep the cases, conditions, bodies,
  evaluation order, and unrelated source identical where the syntax allows.
  Compare the complete NCS files with `cmp` and capture the exit statuses.
  Identical behavior, successful compilation, and equal file sizes alone do
  not establish bytecode parity.
- For a vanilla parity claim, compare each compiled output to the original NCS
  extracted independently from the exact game archive. Identify the archive and
  resource in the response. For compiler or code-generation comparisons, repeat
  the comparison with a second compiler where available. Report agreement between
  compilers separately from agreement with retail. If a second compiler or the
  retail file is unavailable, state which comparison remains unverified.
- In the response, embed actual terminal output beside each verification claim.
  For NCS comparisons, label the inputs and show the `cmp` results for the
  relevant pairs, including the exit statuses. For a mismatch, show both file
  sizes, distinguish header differences from the first differing instruction,
  and use a hex dump or disassembly to explain the instruction change. Follow
  the evidence with the exact commands needed to reproduce the compilation and
  comparisons, including compiler versions or revisions, flags, and required
  inputs. Use paths or name the prerequisites when a command depends on local
  game data.

## Repository layout and build checks

`odynsscomp` is a Cargo workspace with four crates:
- `crates/odynsscomp` — compiler library (`std`-only at runtime; zero runtime
  dependencies). `kotor-ncs-isa` from `kolto-labs/bioware-formats` (`v0.4.0`) is
  a test-only dev-dependency for `tests/isa_agreement.rs` and does not reach
  consumers.
- `crates/odynsscomp-cli` — `odynsscomp` CLI binary (argv-compatible with
  `nwnnsscomp.exe`).
- `crates/bionsscomp` and `crates/bionsscomp-cli` — backwards-compatibility
  shims re-exporting `odynsscomp` under the legacy crate/binary name.

Standard verification commands (see `README.md` and `CONTRIBUTING.md`):

- Build: `cargo build --all-targets`
- Test: `cargo test --all`
- Lint: `cargo clippy --all-targets --all-features -- -D warnings`
- Format check: `cargo fmt --all --check`
- Golden corpus (when local data is available):
  `ODYNSSCOMP_CORPUS=/path/to/corpus cargo test --all`

## Constraints

- **MSRV is 1.77**, matching OdyPatcher. CI builds on 1.77.2. Do not add
  runtime dependencies or raise the MSRV without a stated reason.
- **No game data in the repository.** Never commit `nwscript.nss`, `*.ncs`,
  `nwnnsscomp.exe`, or `/corpus/`. The golden tests in
  `crates/odynsscomp/tests/golden.rs` skip cleanly when `ODYNSSCOMP_CORPUS` is
  unset.
