//! Compare the complete compiler output for each NSS in a sparse edits tree
//! with that of the corresponding original source. This only checks stability
//! relative to the baseline source. It cannot verify retail provenance.
//!
//! Usage: verify_pairs BEFORE AFTER TABLE GAME REL_GLOBAL_DIR [EXTRA_INCLUDE_DIR]
//! Includes come exclusively from BEFORE and the optional extra directory.
//! Require a trusted, self-contained routine table. JSONL offsets are zero-based.
//! Compiler errors and unequal pairs are results. Setup and IO errors stop the run.
mod common;
use common::{collect, invalid, quote, relative};
use odynsscomp::preprocessor::decode_source;
use odynsscomp::{compile, CompileOptions, Game, NwScript};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;

fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())))
}

fn number(n: Option<usize>) -> String {
    n.map_or_else(|| "null".into(), |n| n.to_string())
}

struct Context<'a> {
    before: &'a Path,
    after: &'a Path,
    table: &'a NwScript,
    globals: &'a Path,
    extra: Option<&'a Path>,
}

impl Context<'_> {
    fn check(&self, edited: &Path) -> io::Result<String> {
        let name = relative(self.after, edited)?;
        let original = self.before.join(&name);
        // Both versions have exactly the same logical origin. An edited sibling
        // must never leak into an independent pair comparison.
        let mut options = CompileOptions::new(self.table)
            .with_restricted_includes()
            .with_source_name(
                original
                    .to_str()
                    .ok_or_else(|| invalid("non-UTF8 source path"))?,
            )
            .with_include_path(original.parent().ok_or_else(|| invalid("missing parent"))?)
            .with_include_path(self.globals);
        if let Some(extra) = self.extra {
            options = options.with_include_path(extra);
        }
        let a = compile(&decode_source(&std::fs::read(original)?), &options);
        let b = compile(&decode_source(&std::fs::read(edited)?), &options);
        let (status, offset, error) = match (&a, &b) {
            (Err(e), _) => ("before_error", None, quote(&e.to_string())),
            (_, Err(e)) => ("after_error", None, quote(&e.to_string())),
            (Ok(old), Ok(new)) => match first_difference(old, new) {
                Some(i) => ("different", Some(i), "null".into()),
                None => ("exact", None, "null".into()),
            },
        };
        Ok(format!(
            r#"{{"path":{},"status":"{status}","first_difference":{},"before_bytes":{},"after_bytes":{},"error":{error}}}"#,
            quote(&name),
            number(offset),
            number(a.as_ref().ok().map(Vec::len)),
            number(b.as_ref().ok().map(Vec::len))
        ))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !(5..=6).contains(&args.len()) {
        return Err("expected BEFORE AFTER TABLE GAME REL_GLOBAL_DIR [EXTRA_INCLUDE_DIR]".into());
    }
    let before = Path::new(&args[0]).canonicalize()?;
    let after = Path::new(&args[1]).canonicalize()?;
    let game = Game::parse(&args[3]).ok_or("invalid game")?;
    let globals = before.join(&args[4]).canonicalize()?;
    if !globals.is_dir() || !globals.starts_with(&before) {
        return Err("REL_GLOBAL_DIR must be a directory inside BEFORE".into());
    }
    let extra = args
        .get(5)
        .map(|s| Path::new(s).canonicalize())
        .transpose()?;
    if before.starts_with(&after)
        || after.starts_with(&before)
        || extra
            .as_ref()
            .is_some_and(|p| p.starts_with(&after) || after.starts_with(p))
    {
        return Err("AFTER must be separate from the include trees".into());
    }
    // Preflight all roots to reject case collisions and symlinks.
    collect(&before, &mut Vec::new())?;
    if let Some(dir) = &extra {
        collect(dir, &mut Vec::new())?;
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    collect(&after, &mut paths)?;
    paths.sort();
    let text = decode_source(&std::fs::read(&args[2])?);
    if text.lines().any(|l| {
        l.trim_start_matches(|c| !matches!(c, '!'..='~'))
            .starts_with("#include")
    }) {
        return Err("expected self-contained routine table".into());
    }
    let table = NwScript::from_source(game, text)?;
    let ctx = &Context {
        before: &before,
        after: &after,
        globals: &globals,
        extra: extra.as_deref(),
        table: &table,
    };
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8)
        .min(paths.len());
    let mut rows = vec![String::new(); paths.len()];
    thread::scope(|scope| -> io::Result<()> {
        let mut jobs = vec![];
        for i in 0..workers {
            let files = paths.iter().enumerate().skip(i).step_by(workers);
            jobs.push(
                thread::Builder::new()
                    .stack_size(8 * 1024 * 1024)
                    .spawn_scoped(scope, move || {
                        files
                            .map(|(idx, file)| Ok((idx, ctx.check(file)?)))
                            .collect::<io::Result<Vec<_>>>()
                    })?,
            );
        }
        for job in jobs {
            for (idx, row) in job.join().expect("compiler thread panicked")? {
                rows[idx] = row;
            }
        }
        Ok(())
    })?;
    for row in rows {
        println!("{row}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unequal_lengths_and_header_changes_count() {
        assert_eq!(first_difference(b"NCS", b"NCS"), None);
        assert_eq!(first_difference(b"NCS", b"NCS "), Some(3));
        assert_eq!(first_difference(b"NCS ", b"NCS"), Some(3));
        assert_eq!(first_difference(b"NCS", b"NcS"), Some(1));
    }

    #[test]
    fn both_inputs_use_the_unedited_source_for_include_resolution() {
        let root = std::env::temp_dir().join(format!("verify-pairs-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let before = root.join("before");
        let after = root.join("after");
        let global = before.join("global");
        for dir in [&before, &after, &global] {
            std::fs::create_dir(dir).unwrap();
        }
        for (dir, value) in [(&before, 1), (&global, 2), (&after, 3)] {
            std::fs::write(
                dir.join("common.nss"),
                format!("const int VALUE = {value};"),
            )
            .unwrap();
        }
        let input = before.join("example.nss");
        let edited = after.join("example.nss");
        let table = NwScript::empty(Game::K1);
        let ctx = Context {
            before: &before,
            after: &after,
            table: &table,
            globals: &global,
            extra: None,
        };
        std::fs::write(&input, "void main(){int n = 1;}").unwrap();
        std::fs::write(&edited, "#include \"common\"\nvoid main(){int n = VALUE;}").unwrap();
        assert!(ctx.check(&edited).unwrap().contains(r#""status":"exact""#));
        std::fs::write(&input, "void main(){int n = 2;}").unwrap();
        let result = ctx.check(&edited).unwrap();
        assert!(result.contains(r#""status":"different""#));
        assert!(result.contains(r#""first_difference":28,"#));
        std::fs::write(&edited, "void main{").unwrap();
        assert!(ctx
            .check(&edited)
            .unwrap()
            .contains(r#""status":"after_error""#));
        std::fs::write(&input, "void main{").unwrap();
        assert!(ctx
            .check(&edited)
            .unwrap()
            .contains(r#""status":"before_error""#));
        std::fs::remove_dir_all(root).unwrap();
    }
}
