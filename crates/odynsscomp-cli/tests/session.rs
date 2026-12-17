//! Exercise the binary protocol over live pipes, including requests following
//! errors and changes to files in an already running session.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn compiler() -> Command {
    Command::new(env!("CARGO_BIN_EXE_odynsscomp"))
}

fn request(
    input: &mut impl Write,
    output: &mut impl BufRead,
    path: &Path,
    local: Option<&Path>,
    expected: &str,
) -> Vec<u8> {
    write!(input, "{}", path.display()).unwrap();
    if let Some(dir) = local {
        write!(input, "\t{}", dir.display()).unwrap();
    }
    writeln!(input).unwrap();
    input.flush().unwrap();
    let mut header = String::new();
    output.read_line(&mut header).unwrap();
    let (status, size) = header.trim_end().split_once(' ').unwrap();
    assert_eq!(status, expected);
    let mut bytes = vec![0; size.parse().unwrap()];
    output.read_exact(&mut bytes).unwrap();
    bytes
}

#[test]
fn session_matches_individual_compiles_and_reloads_sources_and_headers() {
    let root = std::env::temp_dir().join(format!("ody session {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let local = root.join("local");
    let sources = root.join("sources");
    fs::create_dir(&sources).unwrap();
    fs::create_dir(&local).unwrap();
    let table = root.join("table.nss");
    let input = sources.join("test.nss");
    let sibling = sources.join("common.nss");
    let expected = root.join("expected.ncs");
    fs::write(&table, "").unwrap();
    fs::write(root.join("common.nss"), "const int VALUE = 1;").unwrap();
    fs::write(local.join("common.nss"), "const int VALUE = 2;").unwrap();
    fs::write(&input, "#include \"common\"\nvoid main(){int n = VALUE;}").unwrap();
    let base = || {
        let mut cmd = compiler();
        cmd.args(["--game", "2", "--nwscript"]).arg(&table);
        cmd
    };
    let single = |dir: Option<&Path>| {
        let mut cmd = base();
        cmd.arg("--restrict-includes");
        if let Some(local) = dir {
            cmd.arg("-i").arg(local);
        }
        let output = cmd
            .arg("-i")
            .arg(&root)
            .arg(&input)
            .arg("-o")
            .arg(&expected)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        fs::read(&expected).unwrap()
    };
    let mut child = base()
        .arg("--session")
        .arg("-i")
        .arg(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut greeting = String::new();
    reader.read_line(&mut greeting).unwrap();
    assert_eq!(greeting, "ODYNSSCOMP_SESSION_1\n");

    let first = request(&mut writer, &mut reader, &input, None, "OK");
    assert_eq!(first, single(None));
    let second = request(&mut writer, &mut reader, &input, Some(&local), "OK");
    assert_eq!(second, single(Some(&local)));
    assert_ne!(first, second);
    assert_eq!(first, request(&mut writer, &mut reader, &input, None, "OK"));

    fs::write(&sibling, "const int VALUE = 3;").unwrap();
    let third = request(&mut writer, &mut reader, &input, Some(&local), "OK");
    assert_eq!(third, single(Some(&local)));
    assert_ne!(third, second);
    fs::write(&sibling, "const int VALUE = 4;").unwrap();
    let fourth = request(&mut writer, &mut reader, &input, None, "OK");
    assert_eq!(fourth, single(None));
    assert_ne!(third, fourth);

    fs::write(
        &input,
        "#include \"../common\"\nvoid main(){int n = VALUE;}",
    )
    .unwrap();
    let err = request(&mut writer, &mut reader, &input, None, "ERR");
    assert!(String::from_utf8(err)
        .unwrap()
        .contains("Unable to open the include file"));
    fs::write(&input, b"void main() {string s = \"\\n\x80\xff\";}").unwrap();
    assert_eq!(
        request(&mut writer, &mut reader, &input, None, "OK"),
        single(None)
    );
    drop(writer);
    assert!(child.wait().unwrap().success());
    assert!(!input.with_extension("ncs").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn session_rejects_standalone_paths_and_output_switches() {
    for extra in [vec!["source.nss"], vec!["-o", "file.ncs"]] {
        let output = compiler().arg("--session").args(extra).output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8(output.stderr)
            .unwrap()
            .contains("--session reads requests"));
    }
}
