//! Backwards-compatibility binary shim for [`odynsscomp_cli`].

use std::process::ExitCode;

fn main() -> ExitCode {
    odynsscomp_cli::run_cli("bionsscomp")
}
