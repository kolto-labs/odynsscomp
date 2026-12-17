//! A compiler launched from another directory must still use the source's includes.
use std::fs;
use std::process::Command;

#[test]
fn a_header_in_the_working_directory_cannot_shadow_the_source_sibling() {
    let base = std::env::temp_dir().join(format!("odynsscomp-include-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let source = base.join("src");
    fs::create_dir(&source).unwrap();
    let table = base.join("table.nss");
    let input = source.join("input.nss");
    fs::write(&table, "").unwrap();
    fs::write(
        &input,
        "#include \"common\"\nvoid main() { int n = VALUE; }",
    )
    .unwrap();
    fs::write(source.join("common.nss"), "const int VALUE = 77;").unwrap();
    fs::write(base.join("common.nss"), "const int VALUE = 99;").unwrap();

    let compile = |cwd: &std::path::Path| {
        let output = cwd.join("output.ncs");
        let status = Command::new(env!("CARGO_BIN_EXE_odynsscomp"))
            .current_dir(cwd)
            .args(["--restrict-includes", "--nwscript"])
            .arg(&table)
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success());
        fs::read(output).unwrap()
    };
    let local = compile(&source);
    let elsewhere = compile(&base);
    fs::remove_dir_all(base).unwrap();
    assert_eq!(local, elsewhere);
}
