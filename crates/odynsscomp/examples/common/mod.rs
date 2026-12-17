use std::collections::BTreeSet;
use std::fmt::Write;
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason.into())
}

pub(super) fn relative(root: &Path, path: &Path) -> io::Result<String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| invalid("path outside root"))?;
    Ok(relative
        .to_str()
        .ok_or_else(|| invalid("non-UTF8 path"))?
        .replace(std::path::MAIN_SEPARATOR, "/"))
}

pub(super) fn collect(dir: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    // Case-insensitive fallback otherwise depends on the filesystem's directory order.
    let mut names = BTreeSet::new();
    for entry in dir.read_dir()? {
        let entry = entry?;
        let path = entry.path();
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("non-UTF8 path"))?;
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(invalid(format!("case collision in {}", dir.display())));
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if name != ".git" {
                collect(&path, paths)?;
            }
        } else if !kind.is_file() {
            return Err(invalid(format!(
                "expected regular file: {}",
                path.display()
            )));
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("nss"))
        {
            paths.push(path);
        }
    }
    Ok(())
}

// Keep the example std-only like the compiler.
pub(super) fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' | '\0'..='\x1f' => write!(out, "\\u{:04x}", c as u32).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}
