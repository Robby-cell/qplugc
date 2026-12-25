use std::{fs, path::Path, process::Command};

use tempfile::tempdir;

fn run(dir: &Path, args: &[&str], success: bool) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_qplugc"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
    assert_eq!(result.status.success(), success, "{args:?}: {stderr}");
    stderr
}

#[test]
fn project_relative_paths_and_overrides() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let project = dir.join("my project");
    fs::create_dir(&project).unwrap();
    fs::write(
        project.join("qsys.toml"),
        r#"
 [compile]
 input="main.lua"
 output="dist/Demo.qplug"
 comments=true
 line_endings="crlf"
 [package]
 mode="Legacy"
 [deploy]
 documents="local-docs"
 "#,
    )
    .unwrap();
    fs::write(
        project.join("main.lua"),
        "--[[ #include \"a.lua\" ]]\nif Controls then\nend\n",
    )
    .unwrap();
    fs::write(project.join("a.lua"), "local x = 5\n").unwrap();
    let cfg = "my project/qsys.toml";
    run(dir, &["compile", cfg, "--check"], true);
    run(dir, &["compile", cfg, "-c", cfg], false);
    run(dir, &["-c", cfg, "compile", "--check"], true);
    assert!(!project.join("dist").exists());
    run(dir, &["-c", cfg, "compile", "--comments=false"], true);
    let out = project.join("dist/Demo.qplug");
    assert_eq!(
        fs::read_to_string(&out).unwrap(),
        "local x = 5\r\nif Controls then\r\nend\r\n"
    );
    run(dir, &["compile", "--config", cfg], false);
    run(dir, &["build", cfg, "--force"], true);
    assert!(!project.join("qsys.qplug").exists());
    assert!(fs::read_to_string(&out).unwrap().contains("BEGIN INCLUDE"));
    run(
        dir,
        &["-c", cfg, "build", "--force", "--line-endings", "lf"],
        true,
    );
    let expanded = fs::read_to_string(&out).unwrap();
    assert!(expanded.contains("BEGIN INCLUDE") && !expanded.contains('\r'));
    run(dir, &["-c", cfg, "package"], true);
    assert!(out.with_extension("qplugx").exists());
    run(dir, &["-c", cfg, "package", "-m", "core-only-v3"], true);
    let json = fs::read(out.with_extension("qplugx2")).unwrap();
    assert_eq!(
        qsys_tools::envelope::parse_strict(&json).unwrap()["mode"],
        "CoreOnlyV3"
    );
    run(dir, &["-c", cfg, "deploy"], true);
    assert_eq!(
        expanded,
        fs::read_to_string(project.join("local-docs/QSC/Q-Sys Designer/Plugins/Demo/Demo.qplug"))
            .unwrap()
    );
    run(dir, &["deploy", "-c", cfg], false);
}

#[test]
fn bad_inputs_never_replace_the_last_good_output() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let output = dir.join("main.qplug");
    fs::write(&output, "last good").unwrap();
    for source in [
        "--[[ #include \"missing.lua\" ]]",
        "--[[ #include \"./main.lua\" ]]",
        "--[[ #encode \"missing.bin\" ]]",
    ] {
        fs::write(dir.join("main.lua"), source).unwrap();
        run(dir, &["compile", "main.lua", "--force"], false);
        assert_eq!(fs::read_to_string(&output).unwrap(), "last good");
    }
    fs::write(dir.join("bad.toml"), "[compile]\ncoment=true").unwrap();
    assert!(run(dir, &["compile", "-c", "bad.toml"], false).contains("unknown field"));
}

#[test]
fn forced_output_cannot_alias_sources() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("main.lua"), "--[[ #include \"part.lua\" ]]").unwrap();
    fs::write(dir.join("part.lua"), "return 5").unwrap();
    fs::hard_link(dir.join("part.lua"), dir.join("alias")).unwrap();
    for dest in ["main.lua", "./part.lua", "alias"] {
        run(dir, &["compile", "main.lua", "--force", "-o", dest], false);
    }
    assert_eq!(
        fs::read_to_string(dir.join("part.lua")).unwrap(),
        "return 5"
    );
}

#[test]
fn project_boundary_and_depth() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.lua"),
        "--[[ #include \"../outside.lua\" ]]",
    )
    .unwrap();
    fs::write(dir.join("outside.lua"), "return 1").unwrap();
    assert!(run(dir, &["compile", "src/main.lua"], false).contains("outside the project root"));
    fs::write(dir.join("src/main.lua"), "--[[ #include \"a.lua\" ]]").unwrap();
    fs::write(dir.join("src/a.lua"), "--[[ #include \"b.lua\" ]]").unwrap();
    fs::write(dir.join("src/b.lua"), "return 1").unwrap();
    run(dir, &["compile", "src/main.lua", "--max-depth", "1"], false);
    run(dir, &["compile", "src/main.lua", "--max-depth", "2"], true);
}

#[test]
fn example_project() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    for name in ["qsys.toml", "main.lua", "info.lua"] {
        fs::copy(Path::new("examples/demo").join(name), dir.join(name)).unwrap();
    }
    for cmd in ["prepare", "compile", "package", "deploy"] {
        run(dir, &["-c", "qsys.toml", cmd], true);
    }
    let text = fs::read_to_string(dir.join("dist/Demo.qplug")).unwrap();
    assert!(text.contains("1.0.0.1") && !text.contains("<guid>"));
    let bytes = fs::read(dir.join("dist/Demo.qplugx2")).unwrap();
    assert_eq!(
        qsys_tools::envelope::parse_strict(&bytes).unwrap()["mode"],
        "CoreAndEmulateV3"
    );
}

#[test]
fn deploy_protects_active_configuration() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let cfg = dir.join("project.toml");
    fs::write(&cfg, "[deploy]\ndocuments='docs'\n").unwrap();
    fs::write(dir.join("Demo.qplug"), "new content").unwrap();
    let dest = dir.join("docs/QSC/Q-Sys Designer/Plugins/Demo/Demo.qplug");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::hard_link(&cfg, &dest).unwrap();
    let error = run(
        dir,
        &["-c", "project.toml", "deploy", "Demo.qplug", "--force"],
        false,
    );
    assert!(error.contains("aliases input"));
    assert_eq!(fs::read(dest).unwrap(), fs::read(cfg).unwrap());
}

#[test]
fn compiler_preserves_unicode_across_input_encodings() {
    let tmp = tempdir().unwrap();
    let file = tmp.path().join("main.lua");
    let lua = "-- Café 🎵";
    let marked = format!("\u{feff}{lua}");
    for bytes in [
        marked.as_bytes().to_vec(),
        marked.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        marked.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        marked
            .chars()
            .flat_map(|c| (c as u32).to_le_bytes())
            .collect(),
        marked
            .chars()
            .flat_map(|c| (c as u32).to_be_bytes())
            .collect(),
    ] {
        fs::write(&file, bytes).unwrap();
        assert_eq!(qsys_tools::compiler::compile(&file, false).unwrap(), lua);
    }
}
