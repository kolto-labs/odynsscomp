# odynsscomp

Compiles NWScript source (`.nss`) into compiled scripts (`.ncs`) for
Star Wars: Knights of the Old Republic I and II.

It replaces `nwnnsscomp.exe`. That binary is Windows-only, so Linux and macOS
modders run it under wine, and a patcher that shells out to it has to ship it,
find it, and hope wine is installed. This is a Rust library instead. A patcher
links it and compiles in process: no subprocess, no temporary files, no wine.

## Status

It compiles. Every one of the 2340 shipped script pairs that `nwnnsscomp.exe`
itself builds, this compiler builds to identical bytes, across both games and
all four difficulty tiers. The 30 it declines to build, this one declines too.

Byte equality is the acceptance test, not merely running the same. That is why
this compiler does no optimization at all: the original gates every
optimization it has behind a flag the KOTOR fork left permanently off, so
matching its output means matching that too. `2 + 3` really does emit two
pushes and an add.

| Part | State |
| --- | --- |
| Preprocessor, lexer, parser | done |
| Name resolution, layout, reachability | done |
| Code generation and `.ncs` emission | done |
| `nwscript.nss` routine table parsing | done |
| Command line, argv-compatible with the original | done |
| Decompiling | not supported, and not planned |

Two things the original rejects and this compiler accepts: a definition whose
parameter list disagrees with an earlier prototype, and an argument whose type
does not match the parameter for a handful of engine routines. Seven corpus
scripts are in that gap. Nothing in it changes the bytes of a script that
compiles both ways.

## Use it as a library

```rust
use odynsscomp::{compile, CompileOptions, Game, NwScript};

let nwscript = NwScript::load(Game::K1, "/path/to/kotor/nwscript.nss")?;
let options = CompileOptions::new(&nwscript)
    .with_include_path("/path/to/mod/scripts");

let ncs_bytes = compile(source, &options)?;
```

`compile` returns the bytes. Writing them somewhere is the caller's decision,
which is what lets a patcher compile straight into an archive.

## Use it from the command line

The argument grammar of `nwnnsscomp.exe` is accepted as-is, so existing scripts
and tools keep working:

```sh
odynsscomp -c k_test.nss -o k_test.ncs
```

Longer options cover what the original guessed at:

```sh
odynsscomp --game 2 --nwscript /path/to/tsl/nwscript.nss \
           --include ./scripts k_test.nss -o k_test.ncs
```

| Option | Meaning |
| --- | --- |
| `-c` | Compile. This is the default. |
| `-d` | Decompile. Not supported. |
| `-o <file>` | Where to write the compiled script. |
| `-g`, `--game <1\|2>` | Which game to compile for. Defaults to 1. |
| `-n`, `--nwscript <file>` | Path to that game's `nwscript.nss`. |
| `-i`, `--include <dir>` | Directory to search for included scripts. Repeat to add more. |
| `--restrict-includes` | Keep include lookups within their search directories. Use this for sources staged from game archives. |
| `-O`, `--optimize` | Accepted for compatibility. Leaves the output unchanged. |

With no `--nwscript`, the CLI looks for `nwscript.nss` next to its own binary,
the way the original compiler did.

## Reuse a compiler process

For repeated compiles against one game and one self-contained routine table,
start a local child process with binary pipes for stdin and stdout.

```sh
odynsscomp --session --game 2 --nwscript /path/to/tsl/nwscript.nss -i ./scripts
```

The process reads the table once and emits `ODYNSSCOMP_SESSION_1` followed by
LF on stdout. Send one absolute UTF-8 source path per line. To compile a staged
candidate with the original sibling directory in scope, append a tab and that
absolute directory before LF. Paths cannot contain tabs, CR, LF or NUL.
Requests are limited to 65,536 bytes including LF.

Each response starts with `OK <size>` or `ERR <size>` and LF. Read exactly
`size` bytes (decimal) of raw NCS or UTF-8 diagnostics, respectively. The next
response starts immediately after those bytes. Each response is flushed. An
ordinary compile error leaves the session usable. Startup errors and invalid
transport frames can terminate it with diagnostics on stderr. Close stdin to
exit. No NCS file is written by the session.

The source and all includes are read anew for each request. The including
file's directory is searched first, followed by the main source directory,
the optional per-request directory and the ordered `-i` roots. Sessions always
enable `--restrict-includes`. Restart the process after changing the routine
table. Keep paths and inputs under the caller's control, as with the regular
file-based CLI.

## Scan a source tree without a routine table

Run the syntax scanner on a tree containing game-specific subdirectories. For
example, if `k1` and `k2` each have an `includes` directory, run

```sh
cargo run --release --locked -p odynsscomp --example scan_syntax -- \
  ./scripts k1=k1/includes k2=k2/includes > syntax.jsonl
```

Each optional `subtree=include_directory` adds a search directory for that
subtree. Paths are relative to the scan root. Lookup starts beside the including
file, then checks the main source directory and matching mappings in order.
The scanner rejects symlinks and ASCII case collisions. It assumes the four
stock KotOR engine types and never emits bytecode.

The JSON lines give each source path, the first failing stage or `parsed`,
diagnostic counts, first error and ordered expanded include paths. Expansion
failures leave the include list empty. Syntax errors are data in the output.
Check the exit status for setup or file errors before consuming it.

## Compare a sparse set of source changes

Run this example with an unmodified game-specific NSS tree and a separate
folder containing edited files at the same relative paths.

```sh
cargo run --release --locked -p odynsscomp --example verify_pairs -- \
  /tmp/base/K1 /tmp/edits/K1 /tmp/recovered/K1/nwscript.nss 1 Data/scripts.bif
```

The last two arguments select the game and the global include folder
relative to the original tree. An optional final argument names another
include root. Use a trusted self-contained table. Both builds resolve
includes against the original environment, so check changes to shared
headers by rebuilding all consumers separately. JSONL rows report sizes,
zero-based first differing bytes and compile errors. Check every row, as
successful execution only indicates a completed comparison. Here `exact`
means complete byte equality between the two local builds.

## Why you have to supply `nwscript.nss`

An engine routine is called by index, not by name. `ActionAttack` compiles to
"call routine 37", and 37 is that prototype's position in `nwscript.nss`.

KOTOR II added routines and did not preserve every KOTOR I index. Compile a
KOTOR II script against the KOTOR I table and you get a file that loads, runs,
and calls the wrong engine function. There is no error to catch.

So the routine table is data you supply per game. It is also game data, which
is why this repository ships none of it. Take `nwscript.nss` from your own
installation, or from a modding tool that extracted it.

## Depend on it from OdyPatcher

The repository is public, and `crates.io` is not involved. Use a git dependency
pinned to a tag or commit:

```toml
[dependencies]
odynsscomp = { git = "https://github.com/kolto-labs/odynsscomp.git", tag = "v1.0.0" }
```

Over SSH instead:

```toml
[dependencies]
odynsscomp = { git = "ssh://git@github.com/kolto-labs/odynsscomp.git", tag = "v1.0.0" }
```

If Cargo's built-in SSH client cannot authenticate but `git clone` can, hand the
fetch to the git binary:

```toml
# .cargo/config.toml
[net]
git-fetch-with-cli = true
```

For local development against both trees at once, point at the path and skip
the network:

```toml
[dependencies]
odynsscomp = { path = "../odynsscomp/crates/odynsscomp" }
```

A `[patch]` entry keeps the git dependency in `Cargo.toml` while building
against a local checkout:

```toml
[patch."https://github.com/kolto-labs/odynsscomp.git"]
odynsscomp = { path = "../odynsscomp/crates/odynsscomp" }
```

The library pulls in no third-party crates, so depending on it adds one entry
to your lock file and nothing else.

## Backwards compatibility

This crate was previously developed under the name `bionsscomp`. Compatibility
shim crates (`crates/bionsscomp` and `crates/bionsscomp-cli`) remain in the
workspace re-exporting `odynsscomp` and providing the legacy `bionsscomp`
binary, and the test suite accepts legacy `BIONSSCOMP_*` environment variables as
fallbacks for `ODYNSSCOMP_*`.

## Build and test

```sh
cargo build --all-targets
cargo test --all
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
```

Minimum supported Rust version is **1.77**, matching OdyPatcher. That is the
last toolchain that targeted Windows 7 directly, and the crate stays on it by
taking no dependencies. CI builds on 1.77.2 on every push, so a change that
raises the floor fails there.

## The golden corpus

The acceptance test compiles a `.nss` and compares the bytes to what
`nwnnsscomp.exe` produced for the same input. Byte equality is the bar;
anything less means a script that loads but behaves differently.

The pairs are game data and are not in this repository. Point the tests at a
corpus:

```sh
ODYNSSCOMP_CORPUS=/path/to/corpus cargo test --all
```

The corpus layout:

```text
corpus/
  pairs.jsonl                one JSON object per line
  nwscript/k1/nwscript.nss
  nwscript/k2/nwscript.nss
```

Each line of `pairs.jsonl` names a source, its expected output, and a game:

```json
{"game": "k1", "nss": "nss/k_test.nss", "ncs": "ncs/k_test.ncs"}
```

Keys `nss_path`/`source` and `ncs_path`/`expected` are accepted too. Relative
paths resolve against the corpus root. Without a corpus the test prints what it
skipped and passes, so a fresh checkout is green.

## Layout

```text
crates/odynsscomp/       the library
  src/error.rs           diagnostics, spans, line and column
  src/preprocessor.rs    #include and #define
  src/lexer.rs           text to tokens
  src/parser.rs          tokens to a syntax tree
  src/ast.rs             the syntax tree
  src/sema.rs            names, types, stack slots
  src/codegen.rs         tree to instructions
  src/ncs.rs             the compiled script container
  src/nwscript.rs        per-game routine tables
  tests/pipeline.rs      end to end checks on committed fixtures
  tests/frontend.rs      preprocessor, lexer and parser on the fixtures
  tests/frontend_corpus.rs  parses every script the corpus lists
  tests/golden.rs        byte comparison against the corpus
  tests/fixtures/spec_gaps/  one file per open question, for the Wine oracle
crates/odynsscomp-cli/   the binary
crates/bionsscomp/       backwards-compatibility library shim
crates/bionsscomp-cli/   backwards-compatibility binary shim
```

## Credit

The compiler this one replaces is Torlack's NWScript compiler, written by
Edward T. Smith and later contributed to the Open Knights Consortium under the
BSD 3-Clause license, then ported to KOTOR by Hazard and by tk102 for stoffe.

odynsscomp is an independent Rust reimplementation. It copies no code. It does
copy behaviour on purpose, down to the diagnostic strings, because mod source
and mod tooling were written against that behaviour. See [NOTICE](NOTICE) for
the full attribution.

## License

AGPL-3.0-or-later. See [LICENSE](LICENSE).

Not affiliated with BioWare, Obsidian Entertainment, LucasArts, or Electronic
Arts. Ships no game data.
