use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Project {
    temp: tempfile::TempDir,
    root: PathBuf,
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hw"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap()
}

fn good(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn bad(output: Output, diagnostic: &str) {
    assert!(
        !output.status.success(),
        "expected a failure containing {diagnostic}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(diagnostic),
        "expected {diagnostic:?} in {stderr:?}"
    );
}

impl Project {
    fn new() -> Self {
        Self::init(&["init", "--no-git", "bench"])
    }

    fn with_git() -> Self {
        Self::init(&["init", "bench"])
    }

    fn init(args: &[&str]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        good(run(temp.path(), args));
        let root = temp.path().join("bench");
        Self { temp, root }
    }

    fn hw(&self, args: &[&str]) -> String {
        good(run(&self.root, args))
    }

    fn file(&self, name: &str, data: &str) {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn assert_link(&self, design: &str, version: &str) {
        assert_eq!(
            fs::read_link(self.root.join(design).join("latest")).unwrap(),
            Path::new("versions").join(version)
        );
    }
}

fn writable_tree(path: &Path) {
    if let Ok(meta) = path.symlink_metadata() {
        if meta.is_symlink() {
            return;
        }
        fs::set_permissions(
            path,
            fs::Permissions::from_mode(meta.permissions().mode() | 0o700),
        )
        .unwrap();
        if meta.is_dir() {
            for entry in path.read_dir().unwrap() {
                writable_tree(&entry.unwrap().path());
            }
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        writable_tree(self.temp.path());
    }
}

#[test]
fn creates_only_needed_directories_and_freezes_without_advancing() {
    let project = Project::new();
    assert_eq!(fs::read_dir(&project.root).unwrap().count(), 2);
    project.hw(&["design", "new", "mechanical", "bracket"]);
    project.file("mechanical/bracket/latest/bracket.sc", "first edit");
    project.file("mechanical/bracket/latest/bracket.sc", "second edit");
    project.assert_link("mechanical/bracket", "v001");
    bad(
        run(&project.root, &["version", "freeze", "mechanical/bracket"]),
        "unchecked native references",
    );
    project.hw(&["deps", "set", "mechanical/bracket"]);
    project.hw(&["version", "freeze", "mechanical/bracket"]);
    project.assert_link("mechanical/bracket", "v001");
    let file = project
        .root
        .join("mechanical/bracket/versions/v001/bracket.sc");
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o222, 0);
    project.hw(&["version", "new", "mechanical/bracket"]);
    project.assert_link("mechanical/bracket", "v002");
    project.file("mechanical/bracket/latest/bracket.sc", "third edit");
    assert_eq!(fs::read_to_string(&file).unwrap(), "second edit");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    fs::write(file, "external edit").unwrap();
    bad(
        run(&project.root, &["validate"]),
        "frozen revision fingerprint mismatch",
    );
}

#[test]
fn component_pins_variants_and_in_place_archive_remain_resolvable() {
    let project = Project::new();
    for design in ["bracket", "assembly"] {
        project.hw(&["design", "new", "mechanical", design]);
    }
    let reference = "mechanical/bracket/versions/v001/bracket.sc";
    project.file(reference, "bracket bytes");
    project.file("mechanical/assembly/latest/assembly.sc", "assembly bytes");
    bad(
        run(
            &project.root,
            &[
                "deps",
                "set",
                "mechanical/assembly",
                "mechanical/bracket/latest/bracket.sc",
            ],
        ),
        "pinned version",
    );
    project.hw(&["deps", "set", "mechanical/assembly", reference]);
    bad(
        run(&project.root, &["version", "new", "mechanical/assembly"]),
        "dependency must be frozen",
    );
    project.assert_link("mechanical/assembly", "v001");
    assert!(!project
        .root
        .join("mechanical/assembly/versions/v002")
        .exists());
    project.hw(&["deps", "set", "mechanical/bracket"]);
    project.hw(&["archive", "mechanical/bracket"]);
    project.hw(&["version", "freeze", "mechanical/assembly"]);
    project.hw(&["variant", "new", "mechanical/assembly", "short-arm"]);
    project.assert_link("mechanical/assembly/variants/short-arm", "v001");
    project.hw(&["version", "new", "mechanical/assembly/variants/short-arm"]);
    project.assert_link("mechanical/assembly", "v001");
    project.assert_link("mechanical/assembly/variants/short-arm", "v002");
    bad(
        run(&project.root, &["version", "new", "mechanical/bracket"]),
        "archived",
    );
    project.hw(&["validate"]);
    assert!(project.root.join(reference).is_file());
}

#[test]
fn native_addition_invalidates_checked_dependencies() {
    let project = Project::new();
    project.hw(&["design", "new", "electrical", "board"]);
    project.file("electrical/board/latest/board.kicad_pcb", "first");
    project.hw(&["deps", "set", "electrical/board"]);
    project.file("electrical/board/latest/board.kicad_sch", "new source");
    bad(run(&project.root, &["validate"]), "stale dependency check");
    project.hw(&["deps", "set", "electrical/board"]);
    project.hw(&["validate"]);
}

#[test]
fn render_replacement_clears_stale_images_and_preserves_unmanaged_files() {
    let project = Project::new();
    let design = "mechanical/bracket";
    let preview = "mechanical/bracket/latest/renders/preview-iso.png";
    project.hw(&["design", "new", "mechanical", "bracket"]);
    project.file("mechanical/bracket/latest/bracket.sc", "first");
    project.hw(&["deps", "set", design]);
    project.file("agent/tmp/output.png", "first render");
    let first = project.hw(&["render", "source", design]);
    project.hw(&[
        "render",
        "publish",
        design,
        "preview-iso.png",
        "agent/tmp/output.png",
        "--source",
        &first,
    ]);
    project.file("mechanical/bracket/latest/renders/user.png", "user asset");
    project.file("mechanical/bracket/latest/bracket.sc", "second");
    project.hw(&["deps", "set", design]);
    assert!(project
        .hw(&["clean", design, "--dry-run"])
        .contains("preview-iso.png"));
    assert!(project.root.join(preview).exists());
    project.hw(&["clean", design, "--apply"]);
    assert!(!project.root.join(preview).exists());
    bad(
        run(&project.root, &["validate"]),
        "missing generated output",
    );
    bad(
        run(
            &project.root,
            &[
                "render",
                "publish",
                design,
                "preview-iso.png",
                "agent/tmp/output.png",
                "--source",
                &first,
            ],
        ),
        "changed during rendering",
    );
    project.file("agent/tmp/output.png", "second render");
    let second = project.hw(&["render", "source", design]);
    bad(
        run(
            &project.root,
            &[
                "render",
                "publish",
                design,
                "user.png",
                "agent/tmp/output.png",
                "--source",
                &second,
            ],
        ),
        "unmanaged",
    );
    project.hw(&[
        "render",
        "publish",
        design,
        "preview-iso.png",
        "agent/tmp/output.png",
        "--source",
        &second,
    ]);
    assert_eq!(
        fs::read_to_string(project.root.join(preview)).unwrap(),
        "second render"
    );
    project.hw(&["validate"]);
}

#[test]
fn validates_broken_latest_and_refuses_symlinked_destination() {
    let project = Project::new();
    project.hw(&["design", "new", "mechanical", "bracket"]);
    let latest = project.root.join("mechanical/bracket/latest");
    fs::remove_file(&latest).unwrap();
    symlink("versions/v099", &latest).unwrap();
    bad(run(&project.root, &["validate"]), "versions/v099");
    symlink(project.temp.path(), project.root.join("electrical")).unwrap();
    bad(
        run(&project.root, &["design", "new", "electrical", "board"]),
        "expected a directory",
    );
    assert!(!project.temp.path().join("board").exists());
}

fn git(dir: &Path, args: &[&str]) -> String {
    good(
        Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap(),
    )
}

#[test]
fn restores_links_firmware_git_history_and_work_in_progress() {
    let project = Project::new();
    project.hw(&["design", "new", "electrical", "board"]);
    project.hw(&["variant", "new", "electrical/board", "sensor"]);
    project.file("electrical/board/latest/board.kicad_pcb", "board");
    project.file("firmware/controller/boot.c", "initial");
    let repo = project.root.join("firmware/controller");
    git(&repo, &["init", "--object-format=sha1"]);
    git(&repo, &["add", "boot.c"]);
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "initial",
        ],
    );
    let commit = git(&repo, &["rev-parse", "HEAD"]);
    project.hw(&[
        "deps",
        "set",
        "electrical/board",
        "--firmware",
        "firmware/controller",
    ]);
    bad(
        run(&project.root, &["version", "freeze", "electrical/board"]),
        "firmware needs a commit",
    );
    project.hw(&[
        "deps",
        "set",
        "electrical/board",
        "--firmware",
        &format!("firmware/controller@{commit}"),
    ]);
    project.hw(&["version", "freeze", "electrical/board"]);
    project.file("firmware/controller/boot.c", "work in progress");
    project.file("firmware/controller/note.txt", "untracked");
    project.file("firmware/controller/.env", "SECRET=value");
    project.file("agent/handoff.md", "Drawings deferred until fit check");
    project.file("agent/tmp/log.txt", "disposable");
    let archive = project.temp.path().join("bench.zip");
    project.hw(&["export", archive.to_str().unwrap()]);
    let restored = project.temp.path().join("restored");
    project.hw(&[
        "restore",
        archive.to_str().unwrap(),
        restored.to_str().unwrap(),
    ]);
    good(run(&restored, &["validate"]));
    assert_eq!(
        fs::read_link(restored.join("electrical/board/latest")).unwrap(),
        Path::new("versions/v001")
    );
    assert_eq!(
        fs::read_link(restored.join("electrical/board/variants/sensor/latest")).unwrap(),
        Path::new("versions/v001")
    );
    assert_eq!(
        fs::read_to_string(restored.join("agent/handoff.md")).unwrap(),
        "Drawings deferred until fit check"
    );
    assert_eq!(
        fs::read_to_string(restored.join("firmware/controller/boot.c")).unwrap(),
        "work in progress"
    );
    assert_eq!(
        fs::read_to_string(restored.join("firmware/controller/note.txt")).unwrap(),
        "untracked"
    );
    assert_eq!(
        git(
            &restored.join("firmware/controller"),
            &["rev-parse", "HEAD"]
        ),
        commit
    );
    assert!(!restored.join("firmware/controller/.env").exists());
    assert!(!restored.join("agent/tmp/log.txt").exists());
    assert_eq!(
        restored
            .join("electrical/board/latest/board.kicad_pcb")
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o222,
        0
    );
    bad(
        run(
            &project.root,
            &[
                "restore",
                archive.to_str().unwrap(),
                restored.to_str().unwrap(),
            ],
        ),
        "already exists",
    );
}

#[test]
fn restores_a_normally_extracted_bundle_and_rejects_modified_file_bytes() {
    let project = Project::new();
    project.hw(&["design", "new", "mechanical", "bracket"]);
    project.file("mechanical/bracket/latest/bracket.sc", "native file");
    project.hw(&["deps", "set", "mechanical/bracket"]);
    project.hw(&["version", "freeze", "mechanical/bracket"]);
    let archive = project.temp.path().join("project.zip");
    project.hw(&["export", archive.to_str().unwrap()]);
    let extracted = project.temp.path().join("extracted");
    zip::ZipArchive::new(fs::File::open(archive).unwrap())
        .unwrap()
        .extract(&extracted)
        .unwrap();
    assert!(fs::read_to_string(extracted.join("RESTORE.md"))
        .unwrap()
        .contains("hw skills install"));
    let toolchain: serde_json::Value =
        serde_json::from_slice(&fs::read(extracted.join("toolchain.json")).unwrap()).unwrap();
    assert!(toolchain["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool["name"] == "Blender"));
    assert!(toolchain["mcp"]
        .as_array()
        .unwrap()
        .iter()
        .any(|server| server["name"] == "SolidCraft MCP"));
    assert!(!extracted.join("project/mechanical/bracket/latest").exists());
    let restored = project.temp.path().join("restored");
    project.hw(&[
        "restore",
        extracted.to_str().unwrap(),
        restored.to_str().unwrap(),
    ]);
    good(run(&restored, &["validate"]));
    assert_eq!(
        fs::read_to_string(restored.join("mechanical/bracket/latest/bracket.sc")).unwrap(),
        "native file"
    );
    fs::write(
        extracted.join("project/mechanical/bracket/versions/v001/bracket.sc"),
        "incorrect bytes",
    )
    .unwrap();
    let rejected = project.temp.path().join("rejected");
    bad(
        run(
            &project.root,
            &[
                "restore",
                extracted.to_str().unwrap(),
                rejected.to_str().unwrap(),
            ],
        ),
        "checksum mismatch",
    );
    assert!(!rejected.exists());
}

#[test]
fn installs_bundled_codex_skill_from_a_nested_directory_and_preserves_edits() {
    let project = Project::new();
    project.hw(&["design", "new", "mechanical", "bracket"]);
    let nested = project.root.join("mechanical/bracket/latest");
    good(run(&nested, &["skills", "install"]));
    let skill_dir = project.root.join(".agents/skills/hw-workspace");
    let manifest = skill_dir.join("SKILL.md");
    let installed = fs::read_to_string(&manifest).unwrap();
    assert_eq!(installed, include_str!("../skills/hw-workspace/SKILL.md"));
    assert!(installed.contains("Use SolidCraft for mechanical authoring"));
    assert!(installed.contains("Use PCBCraft for new electrical designs"));
    assert!(installed
        .contains("Use FieldCraft for supported structural, thermal and fluid simulations"));
    let agents = fs::read_to_string(project.root.join("AGENTS.md")).unwrap();
    assert!(agents.contains("Use SolidCraft for mechanical CAD, PCBCraft for new boards"));
    assert!(agents.contains("FieldCraft for supported structural, thermal and fluid simulations"));
    assert_eq!(
        fs::read_to_string(skill_dir.join("project-agents.md")).unwrap(),
        include_str!("../skills/hw-workspace/project-agents.md")
    );
    assert!(project
        .hw(&["skills", "install"])
        .contains("Already installed"));
    fs::write(&manifest, "local notes").unwrap();
    bad(
        run(&project.root, &["skills", "install"]),
        "differs from the bundled skill",
    );
    assert_eq!(fs::read_to_string(&manifest).unwrap(), "local notes");
}

#[test]
fn prereq_reports_versions_missing_tools_and_redacted_mcp_status_outside_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).unwrap();
    for (name, body) in [
        ("blender", "printf '%s\n' 'Blender 4.2.3'"),
        ("kicad-cli", "printf '%s\n' '9.0.2+package1'"),
        ("pcbcraft-cli", "printf '%s\\n' 'pcbcraft-cli 0.2.0'"),
        ("fieldcraft-cli", "printf '%s\\n' 'fieldcraft-cli 0.9.1'"),
        (
            "solidcraft-cli",
            "printf '%s\n' 'solidcraft-cli 0.55.0-rc.2'",
        ),
        ("foamVersion", "printf '%s\n' '13'"),
        (
            "ngspice",
            "printf '%s\n' '****' '** ngspice-44.2 : Circuit level simulation program'",
        ),
        (
            "codex",
            r#"if [ "$1" = "--version" ]; then
                  printf '%s\n' 'codex-cli 0.140.0'
               else
                  printf '%s\n' '[{"name":"solidcraft","enabled":true,"transport":{"env":{"TOKEN":"fixture-secret"}}},{"name":"blender-mcp","enabled":false}]'
               fi"#,
        ),
    ] {
        let path = bin.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let report = good(
        Command::new(env!("CARGO_BIN_EXE_hw"))
            .current_dir(dir.path())
            .env("PATH", &bin)
            .args(["prereq", "--json"])
            .output()
            .unwrap(),
    );
    assert!(!report.contains("fixture-secret"));
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    let tool = |name| {
        report["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()
    };
    let server = |name| {
        report["mcp"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()
    };
    assert_eq!(tool("Blender")["status"], "older_than_tested");
    assert_eq!(tool("SolidCraft")["status"], "older_than_tested");
    assert_eq!(tool("PCBCraft")["status"], "available");
    assert_eq!(tool("FieldCraft")["version"], "0.9.1");
    assert_eq!(tool("KiCad")["status"], "available");
    assert_eq!(tool("KiCad")["version"], "9.0.2");
    assert_eq!(tool("Git")["status"], "missing");
    assert_eq!(tool("OpenFOAM")["version"], "13");
    assert_eq!(tool("ngspice")["version"], "44.2");
    assert_eq!(server("SolidCraft MCP")["status"], "configured");
    assert_eq!(server("Blender MCP")["status"], "disabled");
    assert_eq!(server("PCBCraft MCP")["status"], "not_configured");
    assert_eq!(server("FieldCraft MCP")["status"], "not_configured");
    assert_eq!(server("KiCad MCP")["status"], "not_configured");
}

#[test]
fn validate_tracks_craft_native_json_and_pcbcraft_project_assets() {
    let project = Project::new();
    project.hw(&["design", "new", "mechanical", "bracket"]);
    project.hw(&["design", "new", "electrical", "controller"]);
    project.file(
        "mechanical/bracket/latest/part.json",
        r#"{"format":"solidcraft/78","name":"part"}"#,
    );
    project.file(
        "electrical/controller/latest/pcb/project.json",
        r#"{"format":"pcbcraft-project/68"}"#,
    );
    project.file(
        "electrical/controller/latest/pcb/boards/board-1/board.json",
        r#"{"format":"pcbcraft-board/59","tracks":[]}"#,
    );
    project.file(
        "electrical/controller/latest/pcb/sheets/sheet-1.json",
        r#"{"format":"pcbcraft-sheet/10","name":"Sheet"}"#,
    );

    bad(
        run(&project.root, &["validate"]),
        "unchecked native references",
    );
    project.hw(&["deps", "set", "mechanical/bracket"]);
    project.hw(&["deps", "set", "electrical/controller"]);
    project.file(
        "electrical/controller/latest/manufacturing/report.json",
        "{}",
    );
    project.file(
        "electrical/controller/latest/pcb/boards/board-1/notes.json",
        "{}",
    );
    project.hw(&["validate"]);

    project.file(
        "electrical/controller/latest/pcb/assets/footprint-geometry.bin",
        "asset",
    );
    bad(
        run(&project.root, &["validate"]),
        "electrical/controller v001: stale dependency check",
    );
    project.hw(&["deps", "set", "electrical/controller"]);
    project.file(
        "electrical/controller/latest/pcb/sheets/sheet-1.json",
        r#"{"format":"pcbcraft-sheet/10","name":"Edited"}"#,
    );
    bad(
        run(&project.root, &["validate"]),
        "electrical/controller v001: stale dependency check",
    );
    project.hw(&["deps", "set", "electrical/controller"]);
    project.file(
        "mechanical/bracket/latest/part.json",
        r#"{"format":"solidcraft/78","name":"edited part"}"#,
    );
    bad(
        run(&project.root, &["validate"]),
        "mechanical/bracket v001: stale dependency check",
    );
}

#[test]
fn validate_tracks_packed_pcbcraft_and_fieldcraft_inputs() {
    let project = Project::new();
    project.hw(&["design", "new", "electrical", "packed-board"]);
    project.hw(&["design", "new", "mechanical", "analysis"]);
    project.file(
        "electrical/packed-board/latest/main.pc",
        "packed board fixture",
    );
    project.file(
        "mechanical/analysis/latest/input.fieldcraft",
        "packed analysis fixture",
    );
    bad(
        run(&project.root, &["validate"]),
        "electrical/packed-board v001: unchecked native references",
    );
    bad(
        run(&project.root, &["validate"]),
        "mechanical/analysis v001: unchecked native references",
    );
    project.hw(&["deps", "set", "electrical/packed-board"]);
    project.hw(&["deps", "set", "mechanical/analysis"]);
    project.hw(&["validate"]);
}

#[test]
fn init_scaffolds_git_and_a_clone_keeps_the_frozen_revision() {
    let project = Project::with_git();
    assert_eq!(
        git(&project.root, &["symbolic-ref", "--short", "HEAD"]),
        "main"
    );
    assert!(git(&project.root, &["remote"]).is_empty());
    assert!(project.root.join(".gitignore").is_file());
    assert!(project.root.join(".gitattributes").is_file());
    assert!(fs::read_to_string(project.root.join(".gitattributes"))
        .unwrap()
        .contains("*.sc diff=solidcraft"));
    project.hw(&["design", "new", "electrical", "controller"]);
    project.file(
        "electrical/controller/latest/project.json",
        r#"{"format":"pcbcraft-project/68"}"#,
    );
    project.file(
        "electrical/controller/latest/manufacturing/controller.bin",
        "published firmware",
    );
    project.file(
        "electrical/controller/latest/manufacturing/gerbers.zip",
        "published archive",
    );
    project.file("agent/tmp/probe.bin", "temporary bytes");
    project.hw(&["deps", "set", "electrical/controller"]);
    project.hw(&["version", "freeze", "electrical/controller"]);
    git(&project.root, &["add", "."]);
    let index = git(&project.root, &["ls-files", "--stage"]);
    assert!(index
        .lines()
        .any(|l| l.starts_with("120000 ") && l.ends_with("electrical/controller/latest")));
    assert!(index.contains("electrical/controller/versions/v001/manufacturing/controller.bin"));
    assert!(index.contains("electrical/controller/versions/v001/manufacturing/gerbers.zip"));
    assert!(!index.contains("agent/tmp/probe.bin"));
    git(
        &project.root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "Freeze design",
        ],
    );
    git(
        project.temp.path(),
        &["clone", "--no-local", "bench", "clone"],
    );
    good(run(&project.temp.path().join("clone"), &["validate"]));
}

#[test]
fn firmware_submodule_can_be_cloned_and_restored_as_a_standalone_repo() {
    let project = Project::with_git();
    project.hw(&["firmware", "new", "controller"]);
    let firmware = project.root.join("firmware/controller");
    assert!(firmware.join(".git").is_dir());
    assert!(git(&project.root, &["status", "--porcelain", "--", "firmware"]).is_empty());
    bad(
        run(
            &project.root,
            &[
                "firmware",
                "add",
                "controller",
                "https://example.invalid/controller.git",
            ],
        ),
        "commit the firmware",
    );
    project.file("firmware/controller/main.c", "initial source");
    git(&firmware, &["add", "."]);
    git(
        &firmware,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "Add firmware",
        ],
    );
    let pin = git(&firmware, &["rev-parse", "HEAD"]);
    let remote = project.temp.path().join("controller.git");
    git(
        project.temp.path(),
        &[
            "clone",
            "--bare",
            firmware.to_str().unwrap(),
            remote.to_str().unwrap(),
        ],
    );
    project.hw(&["firmware", "add", "controller", remote.to_str().unwrap()]);
    assert!(git(
        &project.root,
        &["ls-files", "--stage", "--", "firmware/controller"]
    )
    .starts_with(&format!("160000 {pin} ")));
    assert!(project.root.join(".gitmodules").is_file());

    let remote_consumer = Project::with_git();
    good(
        Command::new(env!("CARGO_BIN_EXE_hw"))
            .current_dir(&remote_consumer.root)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args(["firmware", "add", "controller", remote.to_str().unwrap()])
            .output()
            .unwrap(),
    );
    assert_eq!(
        git(
            &remote_consumer.root.join("firmware/controller"),
            &["rev-parse", "HEAD"]
        ),
        pin
    );

    project.hw(&["design", "new", "electrical", "controller"]);
    project.file(
        "electrical/controller/latest/project.json",
        r#"{"format":"pcbcraft-project/68"}"#,
    );
    project.hw(&[
        "deps",
        "set",
        "electrical/controller",
        "--firmware",
        &format!("firmware/controller@{pin}"),
    ]);
    project.hw(&["version", "freeze", "electrical/controller"]);
    git(&project.root, &["add", "."]);
    git(
        &project.root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "Pin firmware",
        ],
    );
    git(
        project.temp.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "clone",
            "--no-local",
            "--recurse-submodules",
            "bench",
            "clone",
        ],
    );
    let cloned = project.temp.path().join("clone");
    assert!(cloned.join("firmware/controller/.git").is_file());
    good(run(&cloned, &["validate"]));
    fs::write(
        cloned.join("firmware/controller/main.c"),
        "uncommitted source",
    )
    .unwrap();
    let bundle = project.temp.path().join("firmware.zip");
    good(run(&cloned, &["export", bundle.to_str().unwrap()]));
    let restored = project.temp.path().join("restored");
    good(run(
        &cloned,
        &[
            "restore",
            bundle.to_str().unwrap(),
            restored.to_str().unwrap(),
        ],
    ));
    let restored_firmware = restored.join("firmware/controller");
    assert!(restored_firmware.join(".git").is_dir());
    assert!(!restored_firmware.join(".git/config").exists());
    assert_eq!(git(&restored_firmware, &["rev-parse", "HEAD"]), pin);
    assert_eq!(
        fs::read_to_string(restored_firmware.join("main.c")).unwrap(),
        "uncommitted source"
    );
    good(run(&restored, &["validate"]));
}
