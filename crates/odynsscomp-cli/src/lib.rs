//! Command line front end for [`odynsscomp`].
//!
//! The argument grammar of `nwnnsscomp.exe` is accepted as-is, so existing
//! scripts and tools keep working:
//!
//! ```text
//! nwnnsscomp [-cd] infile [-o outfile]
//! ```
//!
//! Longer options are added on top for the things the original guessed at,
//! chiefly which game to compile for and where `nwscript.nss` lives.

use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use odynsscomp::{compile_file, CompileOptions, Game, NwScript, OptimizationLevel};

fn format_usage(program_name: &str) -> String {
    format!(
        "\
{program_name} {version} - NWScript compiler for Knights of the Old Republic I and II

Usage:
  {program_name} [-cd] infile [-o outfile]
  {program_name} --session --game <1|2> --nwscript <file> [-i <dir> ...]

  infile   - name of the input file.
  outfile  - name of the output file.

  -c            Compile the script. This is the default.
  -d            Decompile the script. Not supported.
  -o <file>     Write the compiled script here.
  -g, --game <1|2>       Which game to compile for. Defaults to 1.
  -n, --nwscript <file>  Path to that game's nwscript.nss.
  -i, --include <dir>    Directory to search for included scripts.
                         Repeat the flag to add more.
      --restrict-includes  Keep includes inside their search directories.
      --session          Compile absolute source paths from stdin using the
                         framed binary protocol. Implies --restrict-includes.
  -O, --optimize         Accepted for compatibility. Leaves the output unchanged.
  -h, --help             Show this help.
  -v, --version          Show the version.

{program_name} needs the nwscript.nss from the game you are compiling for.
Engine functions are called by index, and the indexes differ between the two
games. Pass --nwscript, or put nwscript.nss next to {program_name} and it will be
picked up the way the original compiler did.
",
        version = odynsscomp::VERSION,
    )
}

/// Runs the CLI front end with the given binary display name.
pub fn run_cli(program_name: &str) -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();

    match Args::parse(argv) {
        Ok(Args::Help) => {
            print!("{}", format_usage(program_name));
            ExitCode::SUCCESS
        }
        Ok(Args::Version) => {
            println!("{program_name} {}", odynsscomp::VERSION);
            ExitCode::SUCCESS
        }
        Ok(Args::Compile(job)) => match run(job) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        },
        Err(message) => {
            eprintln!("{message}");
            eprintln!();
            eprint!("{}", format_usage(program_name));
            ExitCode::FAILURE
        }
    }
}

fn run(job: Job) -> Result<(), String> {
    let nwscript_path = match job.nwscript {
        Some(path) => path,
        None => default_nwscript_path()
            .ok_or_else(|| "Error: unable to locate nwscript.nss. Pass --nwscript.".to_string())?,
    };

    if job.session {
        // The engine table has its own preprocessor. It is not covered by
        // restricted source lookups, so require a self-contained table.
        let bytes = std::fs::read(&nwscript_path)
            .map_err(|err| format!("{}: {err}", nwscript_path.display()))?;
        let source = odynsscomp::preprocessor::decode_source(&bytes);
        if source.lines().any(|line| {
            line.trim_start_matches(|c: char| !c.is_ascii_graphic())
                .starts_with("#include")
        }) {
            return Err("Error: --session requires a self-contained nwscript.nss".into());
        }
        let table = NwScript::from_source(job.game, source).map_err(|err| err.to_string())?;
        return session(
            &table,
            &job.include_paths,
            job.optimize,
            io::stdin().lock(),
            io::stdout().lock(),
        )
        .map_err(|err| format!("Error: compiler session: {err}"));
    }
    let nwscript = NwScript::load(job.game, &nwscript_path).map_err(|error| error.to_string())?;

    let mut options = CompileOptions::new(&nwscript);
    for directory in &job.include_paths {
        options = options.with_include_path(directory.clone());
    }
    if job.restrict_includes {
        options = options.with_restricted_includes();
    }
    if job.optimize {
        options = options.with_optimization(OptimizationLevel::Basic);
    }

    let bytes = compile_file(&job.input, &options).map_err(|error| error.to_string())?;

    let output = job
        .output
        .unwrap_or_else(|| job.input.with_extension("ncs"));

    std::fs::write(&output, &bytes)
        .map_err(|error| format!("Error: unable to write \"{}\": {error}", output.display()))?;

    println!("Compiled {} to {}", job.input.display(), output.display());
    Ok(())
}

/// One request per line. A fixed-size prefix would also work, but source paths
/// are easy to generate from a file list. Only payloads need binary framing.
fn session(
    table: &NwScript,
    roots: &[PathBuf],
    optimize: bool,
    mut input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    const MAX_LINE: u64 = 65536;
    writeln!(output, "ODYNSSCOMP_SESSION_1")?;
    output.flush()?;
    let mut line = String::new();
    loop {
        line.clear();
        let read = input.by_ref().take(MAX_LINE + 1).read_line(&mut line)?;
        if read == 0 {
            return Ok(());
        }
        if read as u64 > MAX_LINE || !line.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unterminated or oversized request",
            ));
        }
        let request = line
            .trim_end_matches('\n')
            .strip_suffix('\r')
            .unwrap_or_else(|| line.trim_end_matches('\n'));
        let (tag, payload) = match compile_request(table, roots, optimize, request) {
            Ok(bytes) => ("OK", bytes),
            Err(message) => ("ERR", message.into_bytes()),
        };
        writeln!(output, "{tag} {}", payload.len())?;
        output.write_all(&payload)?;
        output.flush()?;
    }
}

fn compile_request(
    table: &NwScript,
    roots: &[PathBuf],
    optimize: bool,
    request: &str,
) -> Result<Vec<u8>, String> {
    let (source, local) = match request.split_once('\t') {
        Some((source, dir)) => (source, Some(Path::new(dir))),
        None => (request, None),
    };
    if request.contains(['\r', '\0'])
        || !Path::new(source).is_absolute()
        || local.is_some_and(|p| !p.is_absolute() || p.to_string_lossy().contains('\t'))
    {
        return Err(
            "expected absolute source path and optional tab-separated absolute include directory"
                .into(),
        );
    }
    let mut opts = CompileOptions::new(table).with_restricted_includes();
    if optimize {
        opts = opts.with_optimization(OptimizationLevel::Basic);
    }
    if let Some(dir) = local {
        opts = opts.with_include_path(dir);
    }
    for dir in roots {
        opts = opts.with_include_path(dir);
    }
    compile_file(source, &opts).map_err(|err| err.to_string())
}

/// Looks for `nwscript.nss` beside the running binary.
///
/// The original compiler required it there, and a lot of modding setups still
/// lay their tools out that way.
fn default_nwscript_path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let candidate = executable.parent()?.join("nwscript.nss");
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// What the command line asked for.
#[derive(Debug, PartialEq)]
enum Args {
    Help,
    Version,
    Compile(Job),
}

/// One compile.
#[derive(Debug, Default, PartialEq)]
struct Job {
    input: PathBuf,
    output: Option<PathBuf>,
    game: Game,
    nwscript: Option<PathBuf>,
    include_paths: Vec<PathBuf>,
    restrict_includes: bool,
    optimize: bool,
    session: bool,
}

impl Args {
    /// Parses arguments, with `argv[0]` already removed.
    fn parse(argv: Vec<String>) -> Result<Args, String> {
        if argv.is_empty() {
            return Ok(Args::Help);
        }

        let mut job = Job::default();
        let mut input: Option<PathBuf> = None;
        let mut index = 0usize;

        while index < argv.len() {
            let arg = argv[index].clone();
            index += 1;

            let mut next = |flag: &str| -> Result<String, String> {
                let value = argv
                    .get(index)
                    .cloned()
                    .ok_or_else(|| format!("Error: {flag} needs a value"))?;
                index += 1;
                Ok(value)
            };

            match arg.as_str() {
                "-h" | "--help" | "/?" => return Ok(Args::Help),
                "-v" | "--version" => return Ok(Args::Version),
                "-c" | "--compile" => {}
                "-d" | "--decompile" => {
                    return Err("Error: decompiling is not supported".to_string());
                }
                "-o" | "--output" => job.output = Some(PathBuf::from(next("-o")?)),
                "-g" | "--game" => {
                    let value = next("--game")?;
                    job.game = Game::parse(&value)
                        .ok_or_else(|| format!("Error: unknown game \"{value}\""))?;
                }
                "-n" | "--nwscript" => job.nwscript = Some(PathBuf::from(next("--nwscript")?)),
                "-i" | "--include" => job.include_paths.push(PathBuf::from(next("--include")?)),
                "--restrict-includes" => job.restrict_includes = true,
                "--session" => job.session = true,
                "-O" | "--optimize" => job.optimize = true,
                other if other.starts_with('-') && other.len() > 1 => {
                    return Err(format!("Error: unrecognized option \"{other}\""));
                }
                other => {
                    if input.is_none() {
                        input = Some(PathBuf::from(other));
                    } else if job.output.is_none() {
                        // The original accepts a bare second path as the output.
                        job.output = Some(PathBuf::from(other));
                    } else {
                        return Err("Error: too many arguments".to_string());
                    }
                }
            }
        }

        if job.session {
            if input.is_some() || job.output.is_some() {
                return Err(
                    "Error: --session reads requests on stdin and writes responses to stdout"
                        .into(),
                );
            }
        } else {
            job.input = input.ok_or_else(|| "Error: no input file".to_string())?;
        }
        Ok(Args::Compile(job))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        Args::parse(list.iter().map(|item| item.to_string()).collect())
    }

    fn job(list: &[&str]) -> Job {
        match args(list).expect("arguments parse") {
            Args::Compile(job) => job,
            other => panic!("expected a compile job, got {other:?}"),
        }
    }

    #[test]
    fn no_arguments_shows_help() {
        assert_eq!(args(&[]), Ok(Args::Help));
    }

    #[test]
    fn the_original_argument_order_still_works() {
        let job = job(&["-c", "k_test.nss", "-o", "k_test.ncs"]);
        assert_eq!(job.input, PathBuf::from("k_test.nss"));
        assert_eq!(job.output, Some(PathBuf::from("k_test.ncs")));
        assert_eq!(job.game, Game::K1);
    }

    #[test]
    fn a_bare_second_path_is_the_output() {
        let job = job(&["k_test.nss", "k_test.ncs"]);
        assert_eq!(job.output, Some(PathBuf::from("k_test.ncs")));
    }

    #[test]
    fn the_game_can_be_chosen() {
        assert_eq!(job(&["--game", "2", "k_test.nss"]).game, Game::K2);
        assert_eq!(job(&["-g", "tsl", "k_test.nss"]).game, Game::K2);
    }

    #[test]
    fn include_directories_stack_up_in_order() {
        let job = job(&["-i", "first", "-i", "second", "k_test.nss"]);
        assert_eq!(job.include_paths.len(), 2);
        assert!(job.include_paths[0].ends_with("first"));
    }

    #[test]
    fn decompiling_is_refused_clearly() {
        let error = args(&["-d", "k_test.ncs"]).expect_err("decompiling is refused");
        assert!(error.contains("not supported"));
    }

    #[test]
    fn an_unknown_option_is_refused() {
        assert!(args(&["-z", "k_test.nss"]).is_err());
    }

    #[test]
    fn a_missing_input_is_refused() {
        assert!(args(&["-c"]).is_err());
    }

    #[test]
    fn an_unknown_game_is_refused() {
        assert!(args(&["-g", "k3", "k_test.nss"]).is_err());
    }

    #[test]
    fn help_and_version_win_over_everything_else() {
        assert_eq!(args(&["-c", "x.nss", "--help"]), Ok(Args::Help));
        assert_eq!(args(&["--version"]), Ok(Args::Version));
    }

    #[test]
    fn usage_names_the_invoked_binary() {
        assert!(format_usage("odynsscomp").starts_with("odynsscomp "));
        assert!(format_usage("bionsscomp").starts_with("bionsscomp "));
    }
}
