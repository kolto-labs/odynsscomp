//! Command line front end for [`odynsscomp`].

use std::process::ExitCode;

fn main() -> ExitCode {
    odynsscomp_cli::run_cli("odynsscomp")
}
