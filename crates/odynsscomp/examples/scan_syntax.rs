//! Preprocess, lex and parse NWScript without a local game install.
//! Usage: scan_syntax ROOT [subtree=include_directory ...]
//! Search roots are relative to ROOT. Earlier mappings take precedence.
//! Emits one JSON object per file. A syntax error is a result, an IO error
//! interrupts the scan. No type checking, compilation or provenance claims.
use odynsscomp::preprocessor::{decode_source, expand, EngineStructures, IncludeResolver};
use odynsscomp::{lexer, parser, Diagnostic};
mod common;
use common::{collect, invalid, quote, relative};
use std::io;
use std::path::{Path, PathBuf};

fn scan(
    path: &Path,
    resolver: &IncludeResolver,
    defaults: &EngineStructures,
) -> io::Result<(Vec<PathBuf>, Vec<Diagnostic>)> {
    let source = decode_source(&std::fs::read(path)?);
    let mut unit = match expand(&source, path, resolver) {
        Ok(unit) => unit,
        Err(error) => return Ok((vec![], error.diagnostics().to_vec())),
    };
    unit.engine_structures.merge_defaults(defaults);
    let lexed = lexer::scan(&unit.source, &unit.engine_structures);
    let mut diagnostics = unit.localize_all(lexed.diagnostics);
    if !diagnostics.iter().any(Diagnostic::is_error) {
        let parsed = parser::parse_detailed(lexed.tokens);
        diagnostics.extend(unit.localize_all(parsed.diagnostics));
    }
    diagnostics.extend(unit.warnings);
    Ok((unit.included_files, diagnostics))
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or_else(|| invalid("expected ROOT [subtree=include_directory ...]"))?,
    )
    .canonicalize()?;
    let mut mappings = vec![];
    for arg in args {
        let (scope, search) = arg
            .split_once('=')
            .ok_or_else(|| invalid("expected subtree=include_directory"))?;
        let scope = root.join(scope).canonicalize()?;
        let search = root.join(search).canonicalize()?;
        if [&scope, &search]
            .iter()
            .any(|p| !p.is_dir() || !p.starts_with(&root))
        {
            return Err(invalid(format!("expected directories under ROOT: {arg}")));
        }
        mappings.push((scope, search));
    }
    let mut paths = vec![];
    collect(&root, &mut paths)?;
    paths.sort();
    let mut defaults = EngineStructures::new();
    for (id, name) in ["effect", "event", "location", "talent"].iter().enumerate() {
        defaults.define(id as u8, *name);
    }
    for path in paths {
        let mut resolver = IncludeResolver::new();
        resolver.restrict_includes(true);
        // Match compile_file for nested includes outside the main source folder.
        if let Some(parent) = path.parent() {
            resolver.push_path(parent);
        }
        for (scope, search) in &mappings {
            if path.starts_with(scope) {
                resolver.push_path(search);
            }
        }
        let (files, diagnostics) = scan(&path, &resolver, &defaults)?;
        let includes = files
            .iter()
            .map(|p| relative(&root, p).map(|s| quote(&s)))
            .collect::<io::Result<Vec<_>>>()?
            .join(",");
        let errors = diagnostics.iter().filter(|d| d.is_error()).count();
        let warnings = diagnostics.len() - errors;
        let (status, first) = match diagnostics.iter().find(|d| d.is_error()) {
            Some(d) => (d.stage.to_string(), quote(&d.to_string())),
            None => ("parsed".to_string(), "null".to_string()),
        };
        let name = quote(&relative(&root, &path)?);
        println!(
            r#"{{"path":{name},"status":"{status}","errors":{errors},"warnings":{warnings},"first_error":{first},"includes":[{includes}]}}"#
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_diagnostics_cannot_break_json_lines() {
        assert_eq!(quote("a\n\t\"\\ß"), r#""a\u000a\u0009\u0022\u005cß""#);
    }

    #[test]
    fn includes_are_reported_in_expansion_order_once() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/includes")
            .canonicalize()
            .unwrap();
        let mut resolver = IncludeResolver::new();
        resolver.restrict_includes(true);
        let (includes, diagnostics) =
            scan(&dir.join("top.nss"), &resolver, &EngineStructures::new()).unwrap();
        assert!(!diagnostics.iter().any(Diagnostic::is_error));
        assert_eq!(
            includes,
            [dir.join("inc_a.nss"), dir.join("incs/inc_b.nss")]
        );
    }
}
