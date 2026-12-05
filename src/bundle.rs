use crate::{
    files,
    workspace::{self, Workspace},
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const MANIFEST: &str = "manifest.json";
const PROJECT: &str = "project";

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    workspace: String,
    entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    mode: u32,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Kind {
    Directory,
    File { bytes: u64, sha256: String },
    Link { target: PathBuf },
}

fn exclude(path: &Path) -> bool {
    if ["agent/hw/tmp", "agent/tmp", "agent/cache", "agent/logs"]
        .iter()
        .any(|p| path.starts_with(p))
    {
        return true;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if matches!(
        name.as_ref(),
        ".venv" | "__pycache__" | ".env" | ".netrc" | ".ssh" | ".aws" | ".git-credentials"
    ) || (name.starts_with(".env.") && name != ".env.example")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_rsa")
        || matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("pem" | "key" | "p12")
        )
    {
        return true;
    }
    if let Some(prefix) = path
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == ".git"))
    {
        if !prefix.starts_with("firmware") {
            return true;
        }
        let within = path.strip_prefix(prefix).unwrap();
        return [
            "config",
            "config.worktree",
            "hooks",
            "worktrees",
            "FETCH_HEAD",
        ]
        .iter()
        .any(|p| within.starts_with(p));
    }
    false
}

fn ignored(root: &Path) -> Result<Vec<PathBuf>> {
    let path = root.join("agent/export-ignore.txt");
    if !files::exists(&path) {
        return Ok(Vec::new());
    }
    fs::read_to_string(files::plain(root, Path::new("agent/export-ignore.txt"))?)?
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .map(|s| Ok(files::relative(Path::new(s))?.to_owned()))
        .collect()
}

#[derive(Serialize)]
struct Tool {
    name: &'static str,
    version: Option<String>,
    source: &'static str,
}

fn tools(root: &Path) -> Vec<Tool> {
    let version = env!("CARGO_PKG_VERSION");
    let mut found = vec![Tool {
        name: "hw",
        version: Some(version.into()),
        source: "https://github.com/addestromberg/hardware-development-skill",
    }];
    for (name, binary, flag, source) in [
        (
            "SolidCraft",
            "solidcraft-cli",
            "--version",
            "https://github.com/tangency-labs/solidcraft/releases",
        ),
        (
            "KiCad",
            "kicad-cli",
            "version",
            "https://www.kicad.org/download/",
        ),
        (
            "Blender",
            "blender",
            "--version",
            "https://www.blender.org/download/",
        ),
        ("Git", "git", "--version", "https://git-scm.com/downloads"),
        (
            "Codex",
            "codex",
            "--version",
            "https://developers.openai.com/codex/cli/",
        ),
    ] {
        let version = Command::new(binary)
            .arg(flag)
            .current_dir(root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .map(str::to_owned)
            });
        found.push(Tool {
            name,
            version,
            source,
        });
    }
    found
}

fn restore_guide(workspace: &str) -> String {
    format!(
        r#"# Restore {workspace} for continuation

1. Open a shell or Codex at this extracted bundle. You can ask, “Restore this project for continuation.”
2. Read `toolchain.json` for the detected development tools, versions and official installation sources. Read `project/agent/toolchain.md` if present for project-specific tools, build settings and prerequisites. Check what is installed, and install the needed tools. GPU drivers and credentials must be supplied by the new host. Configure firmware remotes again if needed.
3. Install `hw` from the hardware-development-skill repository if it is missing. The detected `hw` version is in `toolchain.json`.
4. Run `hw restore . ../restored-project` to verify the files, recreate relative symbolic links, restore filesystem permissions and check the workspace. A ZIP can also be passed directly as the source. Pick a new destination directory.
5. Run `hw skills install` in the restored project to make the bundled `hw-workspace` skill available to Codex. Open the project and read `AGENTS.md`, `README.md` and `agent/handoff.md` if present. Review `hw status` and `hw validate` and continue the recorded next task. Resolve tool, credential or project validation issues that affect that task.
"#
    )
}

fn check_firmware_repository(root: &Path, path: &Path) -> Result<()> {
    let meta = root.join(path);
    if !meta.symlink_metadata()?.is_dir() {
        bail!(
            "portable firmware export requires a Git directory, not a linked worktree: {}",
            meta.display()
        );
    }
    let repo = meta.parent().unwrap();
    let format = workspace::git(repo, &["rev-parse", "--show-object-format"])?;
    if format != "sha1"
        || meta.join("shallow").exists()
        || meta.join("objects/info/alternates").exists()
    {
        bail!(
            "firmware export requires a full, self-contained SHA-1 repository: {}",
            repo.display()
        );
    }
    if let Ok(packs) = fs::read_dir(meta.join("objects/pack")) {
        for pack in packs {
            if pack?
                .path()
                .extension()
                .is_some_and(|ext| ext == "promisor")
            {
                bail!(
                    "firmware export requires the full repository history: {}",
                    repo.display()
                );
            }
        }
    }
    Ok(())
}

pub fn export(workspace: &Workspace, output: &Path) -> Result<()> {
    if files::exists(output) {
        bail!("export already exists: {}", output.display());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = workspace
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .context("workspace name is not UTF-8")?;
    workspace.verify_firmware()?;
    let excluded = ignored(&workspace.root)?;
    let tree = files::entries(&workspace.root, &|p| {
        exclude(p) || excluded.iter().any(|x| p.starts_with(x))
    })?;
    let mut manifest = Manifest {
        format: 1,
        workspace: name.into(),
        entries: Vec::new(),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let mut zip = ZipWriter::new(tmp.as_file_mut());
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true);
    let mut checks = BTreeMap::new();
    for e in tree {
        let path = workspace.root.join(&e.path);
        if e.path.starts_with("firmware") && e.path.file_name().is_some_and(|n| n == ".git") {
            check_firmware_repository(&workspace.root, &e.path)?;
        }
        let kind = if e.metadata.is_dir() {
            Kind::Directory
        } else if e.metadata.is_symlink() {
            if e.path.iter().any(|p| p == ".git") {
                bail!(
                    "firmware Git directory contains a symbolic link: {}",
                    e.path.display()
                );
            }
            let target = fs::read_link(&path)?;
            files::link_target(&e.path, &target)?;
            if !path
                .canonicalize()
                .is_ok_and(|p| p.starts_with(&workspace.root))
            {
                bail!("broken or external link: {}", e.path.display());
            }
            Kind::Link { target }
        } else {
            zip.start_file(format!("{PROJECT}/{}", e.path.display()), options)?;
            let mut reader = File::open(&path)?;
            let mut digest = sha2::Sha256::default();
            let mut bytes = 0u64;
            use sha2::Digest;
            let mut buffer = [0; 65536];
            loop {
                let size = reader.read(&mut buffer)?;
                if size == 0 {
                    break;
                }
                digest.update(&buffer[..size]);
                zip.write_all(&buffer[..size])?;
                bytes += size as u64;
            }
            let sha256 = format!("{:x}", digest.finalize());
            checks.insert(e.path.clone(), sha256.clone());
            Kind::File { bytes, sha256 }
        };
        manifest.entries.push(Entry {
            mode: e.mode(),
            path: e.path,
            kind,
        });
    }
    for (path, expected) in checks {
        if files::file_hash(&workspace.root.join(&path))? != expected {
            bail!("file changed during export: {}", path.display());
        }
    }
    zip.start_file(MANIFEST, options)?;
    serde_json::to_writer_pretty(&mut zip, &manifest)?;
    zip.start_file("RESTORE.md", options)?;
    zip.write_all(restore_guide(name).as_bytes())?;
    zip.start_file("toolchain.json", options)?;
    serde_json::to_writer_pretty(
        &mut zip,
        &serde_json::json!({
            "os": std::env::consts::OS, "architecture": std::env::consts::ARCH, "tools": tools(&workspace.root),
        }),
    )?;
    zip.finish()?.sync_all()?;
    tmp.persist_noclobber(output)
        .with_context(|| format!("writing {}", output.display()))?;
    Ok(())
}

enum Source {
    Extracted(PathBuf),
    Zip(ZipArchive<File>),
}

impl Source {
    fn open(path: &Path) -> Result<Self> {
        if path.is_dir() {
            Ok(Self::Extracted(path.canonicalize()?))
        } else {
            Ok(Self::Zip(ZipArchive::new(File::open(path)?)?))
        }
    }

    fn read(&mut self, path: &Path) -> Result<Box<dyn Read + '_>> {
        files::relative(path)?;
        match self {
            Self::Extracted(dir) => {
                let file = files::plain(dir, path)?;
                if !file.is_file() {
                    bail!("expected a regular bundle file: {}", file.display());
                }
                Ok(Box::new(File::open(file)?))
            }
            Self::Zip(zip) => Ok(Box::new(
                zip.by_name(path.to_str().context("invalid bundle entry")?)?,
            )),
        }
    }
}

pub fn restore(source: &Path, output: &Path) -> Result<Vec<String>> {
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let _lock = workspace::lock(parent)?;
    if files::exists(output) {
        bail!("restore destination already exists: {}", output.display());
    }
    let mut source = Source::open(source)?;
    let manifest: Manifest = serde_json::from_reader(source.read(Path::new(MANIFEST))?)?;
    if manifest.format != 1 {
        bail!("unsupported export format: {}", manifest.format);
    }
    let mut paths = BTreeSet::new();
    for entry in &manifest.entries {
        if !paths.insert(files::relative(&entry.path)?) {
            bail!("duplicate entry: {}", entry.path.display());
        }
    }
    let temp = tempfile::tempdir_in(parent)?;
    for entry in &manifest.entries {
        match &entry.kind {
            Kind::Directory => {
                files::directories(temp.path(), &entry.path)?;
            }
            Kind::File { bytes, sha256 } => {
                if let Some(parent) = entry.path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    files::directories(temp.path(), parent)?;
                }
                let dest = temp.path().join(&entry.path);
                let input = source.read(&Path::new(PROJECT).join(&entry.path))?;
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&dest)?;
                if io::copy(&mut input.take(bytes.saturating_add(1)), &mut file)? != *bytes
                    || files::file_hash(&dest)? != *sha256
                {
                    bail!("bundle checksum mismatch: {}", entry.path.display());
                }
            }
            Kind::Link { .. } => {}
        }
    }
    for entry in &manifest.entries {
        if let Kind::Link { target } = &entry.kind {
            let resolved = files::link_target(&entry.path, target)?;
            if !paths.contains(&resolved.as_path()) {
                bail!("bundle link has no target: {}", entry.path.display());
            }
            if let Some(p) = entry.path.parent().filter(|p| !p.as_os_str().is_empty()) {
                files::directories(temp.path(), p)?;
            }
            std::os::unix::fs::symlink(target, temp.path().join(&entry.path))?;
        }
    }
    let root = temp.path().canonicalize()?;
    for entry in &manifest.entries {
        if matches!(entry.kind, Kind::Link { .. })
            && !root
                .join(&entry.path)
                .canonicalize()
                .is_ok_and(|p| p.starts_with(&root))
        {
            bail!("bundle link is broken or escapes: {}", entry.path.display());
        }
    }
    let workspace = Workspace::open(temp.path())?;
    let issues = workspace.validate()?;
    drop(workspace);
    for entry in manifest.entries.iter().rev() {
        if !matches!(entry.kind, Kind::Link { .. }) {
            files::set_mode(&temp.path().join(&entry.path), entry.mode)?;
        }
    }
    fs::rename(temp.path(), output)?;
    Ok(issues)
}
