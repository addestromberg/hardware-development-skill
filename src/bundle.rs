use crate::{
    files, prereq,
    workspace::{self, Workspace},
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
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

fn restore_guide(workspace: &str) -> String {
    format!(
        r#"# Restore {workspace} for continuation

1. Open a shell or Codex at this extracted bundle. You can ask, “Restore this project for continuation.”
2. Read `toolchain.json` for the detected development tools, versions and official installation sources. Read `project/agent/toolchain.md` if present for project-specific tools, build settings and prerequisites. Run `hw prereq --json` on the new box once `hw` is available. Compare it with the exported inventory and install the tools and optional servers needed by this project. GPU drivers and credentials must be supplied by the new host. Restored firmware repositories are standalone checkouts. Configure their remotes again if needed.
3. Install `hw` from the hardware-development-skill repository if it is missing. The detected `hw` version is in `toolchain.json`.
4. Run `hw restore . ../restored-project` to verify the files, recreate relative symbolic links, restore filesystem permissions and check the workspace. A ZIP can also be passed directly as the source. Pick a new destination directory.
5. Run `hw skills install` in the restored project to make the bundled `hw-workspace` skill available to Codex. Open the project and read `AGENTS.md`, `README.md` and `agent/handoff.md` if present. Review `hw status` and `hw validate` and continue the recorded next task. Resolve tool, credential or project validation issues that affect that task.
"#
    )
}

fn firmware_git_dir(root: &Path, marker: &files::Entry) -> Result<PathBuf> {
    let path = root.join(&marker.path);
    if marker.metadata.is_dir() {
        return Ok(path);
    }
    if !marker.metadata.is_file() {
        bail!("invalid firmware Git metadata: {}", marker.path.display());
    }

    // Submodule checkouts store metadata in the parent repository. Only accept registered
    // submodules whose metadata stays inside this workspace's Git module store.
    let repo_path = marker.path.parent().unwrap();
    let pointer = fs::read_to_string(&path)?;
    let target = pointer
        .strip_prefix("gitdir: ")
        .map(str::trim_end)
        .filter(|target| !target.is_empty())
        .context("invalid firmware Git directory pointer")?;
    let actual = root.join(repo_path).join(target).canonicalize()?;
    let modules = files::plain(root, Path::new(".git/modules"))?;
    if !actual.is_dir() || actual == modules || !actual.starts_with(&modules) {
        bail!(
            "firmware Git directory is outside the workspace module store: {}",
            repo_path.display()
        );
    }
    let repo = repo_path.to_str().context("firmware path is not UTF-8")?;
    let registered = workspace::git(
        root,
        &["--literal-pathspecs", "ls-files", "--stage", "--", repo],
    )?;
    if !registered
        .lines()
        .any(|line| line.starts_with("160000 ") && line.ends_with(&format!("\t{repo}")))
    {
        bail!("linked firmware checkout must be a registered submodule: {repo}");
    }
    Ok(actual)
}

fn check_firmware_repository(repo: &Path, meta: &Path) -> Result<()> {
    let format = workspace::git(repo, &["rev-parse", "--show-object-format"])?;
    if format != "sha1"
        || meta.join("commondir").exists()
        || meta.join("reftable").exists()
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

fn export_entries(
    root: &Path,
    skip: &impl Fn(&Path) -> bool,
) -> Result<Vec<(files::Entry, PathBuf)>> {
    let mut result = Vec::new();
    for mut entry in files::entries(root, skip)? {
        let path = root.join(&entry.path);
        if entry.path.starts_with("firmware") && entry.path.file_name().is_some_and(|n| n == ".git")
        {
            let metadata = firmware_git_dir(root, &entry)?;
            check_firmware_repository(path.parent().unwrap(), &metadata)?;
            if metadata != path {
                let prefix = entry.path.clone();
                entry.metadata = metadata.symlink_metadata()?;
                result.push((entry, metadata.clone()));
                for mut child in files::entries(&metadata, &|p| skip(&prefix.join(p)))? {
                    let source = metadata.join(&child.path);
                    child.path = prefix.join(&child.path);
                    result.push((child, source));
                }
                continue;
            }
        }
        result.push((entry, path));
    }
    Ok(result)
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
    let tree = export_entries(&workspace.root, &|p| {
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
    for (e, path) in tree {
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
            checks.insert(path, sha256.clone());
            Kind::File { bytes, sha256 }
        };
        manifest.entries.push(Entry {
            mode: e.mode(),
            path: e.path,
            kind,
        });
    }
    for (path, expected) in checks {
        if files::file_hash(&path)? != expected {
            bail!("file changed during export: {}", path.display());
        }
    }
    zip.start_file(MANIFEST, options)?;
    serde_json::to_writer_pretty(&mut zip, &manifest)?;
    zip.start_file("RESTORE.md", options)?;
    zip.write_all(restore_guide(name).as_bytes())?;
    zip.start_file("toolchain.json", options)?;
    serde_json::to_writer_pretty(&mut zip, &prereq::collect(&workspace.root))?;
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
