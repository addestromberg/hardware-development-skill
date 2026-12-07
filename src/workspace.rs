use crate::files;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

const MARKER: &str = "<!-- hw-workspace: 1 -->";
const KINDS: [&str; 2] = ["mechanical", "electrical"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Record {
    dependency_check: Option<Dependencies>,
    outputs: BTreeMap<PathBuf, Output>,
    frozen: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Dependencies {
    source: String,
    extra_inputs: Vec<PathBuf>,
    targets: Vec<PathBuf>,
    firmware: Vec<Firmware>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Firmware {
    pub repo: PathBuf,
    pub commit: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Output {
    source: String,
    content: String,
}

pub struct Workspace {
    pub root: PathBuf,
    _lock: File,
}

struct Revision {
    id: String,
    path: PathBuf,
}

pub(crate) fn slug(value: &str) -> Result<()> {
    if value.is_empty()
        || !value.as_bytes()[0].is_ascii_alphanumeric()
        || !value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        bail!("expected a lowercase name using letters, digits and hyphens: {value}");
    }
    Ok(())
}

fn design_path(path: &Path) -> Result<()> {
    let parts: Vec<_> = files::relative(path)?
        .to_str()
        .unwrap()
        .split('/')
        .collect();
    match parts.as_slice() {
        [kind, name] | [kind, name, "variants", _] if KINDS.contains(kind) => slug(name)?,
        _ => bail!("expected mechanical/<name>, electrical/<name>, or a variant path"),
    }
    if let [_, _, _, variant] = parts.as_slice() {
        slug(variant)?;
    }
    Ok(())
}

fn version_id(name: &str) -> Result<u32> {
    let n: u32 = name
        .strip_prefix('v')
        .context("expected a version starting with v")?
        .parse()?;
    if n == 0 || name != format!("v{n:03}") {
        bail!("invalid revision: {name}");
    }
    Ok(n)
}

pub fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let result = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("running Git")?;
    if !result.status.success() {
        bail!(
            "git {} in {}: {}",
            args.join(" "),
            repo.display(),
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

fn sorted_paths(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn json_format(path: &Path) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct NativeFormat {
        format: String,
    }

    let reader = io::BufReader::new(File::open(path)?);
    let parsed = serde_json::from_reader::<_, NativeFormat>(reader);
    match parsed {
        Ok(value) => Ok(Some(value.format)),
        Err(error) if error.is_io() => Err(error.into()),
        Err(_) => Ok(None),
    }
}

pub(crate) fn project_agents() -> String {
    format!(
        "{MARKER}\n{}",
        include_str!("../skills/hw-workspace/project-agents.md")
    )
}

fn optional_file(root: &Path, relative: &Path) -> Result<Option<PathBuf>> {
    let mut current = root.to_path_buf();
    for component in files::relative(relative)?.components() {
        current.push(component);
        match current.symlink_metadata() {
            Ok(m) if m.is_symlink() => bail!("unexpected symbolic link: {}", current.display()),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some(current))
}

pub fn init(path: &Path, with_git: bool) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("project needs a name")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let _lock = lock(parent)?;
    if files::exists(path) {
        bail!("project path already exists: {}", path.display());
    }
    let stage = tempfile::tempdir_in(parent)?;
    fs::write(stage.path().join("README.md"), format!("# {name}\n"))?;
    fs::write(stage.path().join("AGENTS.md"), project_agents())?;
    if with_git {
        crate::git_setup::init_project(stage.path())?;
    }
    fs::rename(stage.path(), path)?;
    Ok(())
}

pub fn lock(path: &Path) -> Result<File> {
    let lock = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    fs2::FileExt::lock_exclusive(&lock).context("locking workspace directory")?;
    Ok(lock)
}

impl Workspace {
    pub fn discover(start: &Path) -> Result<Self> {
        let Some(root) = Self::find_root(start)? else {
            bail!("no hw workspace found; run hw init or use a directory inside an existing workspace");
        };
        Self::open(&root)
    }

    pub fn find_root(start: &Path) -> Result<Option<PathBuf>> {
        let start = start.canonicalize()?;
        for dir in start.ancestors() {
            let marker = dir.join("AGENTS.md");
            if marker.symlink_metadata().is_ok_and(|m| m.is_file())
                && fs::read_to_string(marker)?
                    .lines()
                    .any(|line| line == MARKER)
            {
                return Ok(Some(dir.to_owned()));
            }
        }
        Ok(None)
    }

    pub fn open(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let marker = files::plain(&root, Path::new("AGENTS.md"))?;
        if !fs::read_to_string(marker)?
            .lines()
            .any(|line| line == MARKER)
        {
            bail!("workspace marker is missing");
        }
        let _lock = lock(&root)?;
        Ok(Self { root, _lock })
    }

    fn stage(&self) -> Result<tempfile::TempDir> {
        let dir = files::directories(&self.root, Path::new("agent/hw/tmp"))?;
        Ok(tempfile::tempdir_in(dir)?)
    }

    fn location(&self, design: &Path) -> Result<PathBuf> {
        design_path(design)?;
        let dir = files::plain(&self.root, design)?;
        if !dir.is_dir() {
            bail!("expected a design directory: {}", design.display());
        }
        Ok(dir)
    }

    fn revision(&self, design: &Path, id: &str) -> Result<Revision> {
        version_id(id)?;
        self.location(design)?;
        let path = files::plain(&self.root, &design.join("versions").join(id))?;
        if !path.is_dir() {
            bail!("revision is not a directory: {}", path.display());
        }
        Ok(Revision {
            id: id.into(),
            path,
        })
    }

    fn latest(&self, design: &Path) -> Result<Revision> {
        let link = self.location(design)?.join("latest");
        let target = fs::read_link(&link)
            .with_context(|| format!("expected a relative latest link: {}", link.display()))?;
        let target = files::relative(&target)?;
        let id = target
            .strip_prefix("versions")
            .ok()
            .and_then(|p| p.to_str())
            .filter(|s| !s.contains('/'))
            .context("latest must point to versions/<revision>")?;
        self.revision(design, id)
    }

    fn record_path(design: &Path, id: &str) -> PathBuf {
        Path::new("agent/hw")
            .join(design)
            .join(format!("{id}.json"))
    }

    fn record(&self, design: &Path, id: &str) -> Result<Record> {
        let path = Self::record_path(design, id);
        optional_file(&self.root, &path)?
            .map(|p| files::read_json(&p))
            .unwrap_or_else(|| Ok(Record::default()))
    }

    fn store(&self, design: &Path, id: &str, record: &Record) -> Result<()> {
        let path = Self::record_path(design, id);
        files::directories(&self.root, path.parent().unwrap())?;
        optional_file(&self.root, &path)?;
        files::write_json(&self.root.join(path), record)
    }

    fn archived(&self, design: &Path) -> Result<bool> {
        Ok(optional_file(
            &self.root,
            &Path::new("agent/hw").join(design).join("archived"),
        )?
        .is_some())
    }

    fn editable(&self, design: &Path) -> Result<(Revision, Record)> {
        let rev = self.latest(design)?;
        let record = self.record(design, &rev.id)?;
        if self.archived(design)? || record.frozen.is_some() {
            bail!("{} {} is read-only", design.display(), rev.id);
        }
        Ok((rev, record))
    }

    pub fn create(&self, design: &Path) -> Result<()> {
        design_path(design)?;
        let parent = design.parent().unwrap();
        if parent.components().count() > 1 {
            let original = parent.parent().unwrap();
            self.latest(original)?;
            if self.archived(original)? {
                bail!("the parent design is archived");
            }
        }
        files::directories(&self.root, parent)?;
        let dest = self.root.join(design);
        if files::exists(&dest) {
            bail!("design already exists: {}", design.display());
        }
        let stage = tempfile::tempdir_in(self.root.join(parent))?;
        fs::create_dir(stage.path().join("versions"))?;
        fs::create_dir(stage.path().join("versions/v001"))?;
        symlink("versions/v001", stage.path().join("latest"))?;
        fs::rename(stage.path(), dest)?;
        Ok(())
    }

    fn designs(&self) -> Result<Vec<PathBuf>> {
        let mut designs = Vec::new();
        for kind in KINDS {
            let Some(dir) = optional_file(&self.root, Path::new(kind))? else {
                continue;
            };
            for path in sorted_paths(&dir)? {
                if path.symlink_metadata()?.is_file() {
                    continue;
                }
                let design = path.strip_prefix(&self.root)?.to_path_buf();
                design_path(&design)?;
                self.location(&design)?;
                designs.push(design.clone());
                if let Some(variants) = optional_file(&self.root, &design.join("variants"))? {
                    for v in sorted_paths(&variants)? {
                        if v.symlink_metadata()?.is_file() {
                            continue;
                        }
                        let variant = v.strip_prefix(&self.root)?.to_path_buf();
                        design_path(&variant)?;
                        designs.push(variant);
                    }
                }
            }
        }
        designs.sort();
        Ok(designs)
    }

    fn versions(&self, design: &Path) -> Result<Vec<String>> {
        let dir = self.location(design)?.join("versions");
        files::plain(&self.root, &design.join("versions"))?;
        let mut ids = Vec::new();
        for path in sorted_paths(&dir)? {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .context("invalid revision name")?;
            self.revision(design, name)?;
            ids.push(name.to_owned());
        }
        Ok(ids)
    }

    fn contents(&self, rev: &Revision) -> Result<Vec<(PathBuf, String)>> {
        let mut items = Vec::new();
        for e in files::entries(&rev.path, &|_| false)? {
            let path = rev.path.join(&e.path);
            if e.path
                .extension()
                .and_then(|part| part.to_str())
                .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "blend" | "blend1"))
            {
                bail!(
                    "keep Blender working files under agent/: {}",
                    e.path.display()
                );
            }
            let content = if e.metadata.is_dir() {
                "directory".into()
            } else if e.metadata.is_symlink() {
                let target = fs::read_link(&path)?;
                let resolved = files::link_target(&e.path, &target)?;
                if !path.canonicalize().is_ok_and(|p| p.starts_with(&rev.path)) {
                    bail!("broken or external revision link: {}", path.display());
                }
                format!("link:{}:{}", resolved.display(), target.display())
            } else {
                files::file_hash(&path)?
            };
            items.push((e.path, content));
        }
        Ok(items)
    }

    fn seal(&self, rev: &Revision, record: &Record) -> Result<String> {
        files::digest_record((
            self.contents(rev)?,
            &record.dependency_check,
            &record.outputs,
        ))
    }

    fn sources(&self, rev: &Revision, extra: &[PathBuf]) -> Result<(String, bool)> {
        let deliverables = [
            "renders",
            "drawings",
            "documentation",
            "simulations",
            "manufacturing",
            "exports",
        ];
        let entries = files::entries(&rev.path, &|p| {
            p.components().count() == 1 && deliverables.iter().any(|d| p == Path::new(d))
        })?;

        let mut inputs = BTreeSet::new();
        let mut pcb_projects = Vec::new();
        for entry in &entries {
            if !entry.metadata.is_file()
                || !entry
                    .path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            if let Some(format) = json_format(&rev.path.join(&entry.path))? {
                if format.starts_with("solidcraft/") {
                    inputs.insert(entry.path.clone());
                } else if format.starts_with("pcbcraft-project/")
                    && entry.path.file_name().is_some_and(|s| s == "project.json")
                {
                    inputs.insert(entry.path.clone());
                    pcb_projects.push(entry.path.parent().unwrap().to_path_buf());
                }
            }
        }

        for entry in entries {
            if entry.metadata.is_dir() {
                continue;
            }
            let native = entry
                .path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "sc" | "scprt"
                            | "scasm"
                            | "solidcraft"
                            | "pc"
                            | "fieldcraft"
                            | "kicad_pcb"
                            | "kicad_pro"
                            | "kicad_sch"
                            | "kicad_sym"
                            | "kicad_mod"
                            | "step"
                            | "stp"
                            | "iges"
                            | "igs"
                            | "fcstd"
                            | "sldprt"
                            | "sldasm"
                    )
                });
            let pcb_document = pcb_projects.iter().any(|parent| {
                entry.path.strip_prefix(parent).is_ok_and(|rel| {
                    let top = rel.iter().next().and_then(|part| part.to_str());
                    match top {
                        Some("sheets" | "library") => rel
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
                        Some("boards") => {
                            rel.components().count() == 3
                                && rel
                                    .file_name()
                                    .is_some_and(|n| n == "board.json" || n == "instances.json")
                        }
                        Some("assets") => !rel.file_name().is_some_and(|n| {
                            n == ".DS_Store" || n == "Thumbs.db" || n == "desktop.ini"
                        }),
                        _ => false,
                    }
                })
            });
            if native || pcb_document {
                inputs.insert(entry.path);
            }
        }
        inputs.extend(extra.iter().cloned());
        let mut checks = Vec::new();
        for rel in inputs {
            let path = files::plain(&rev.path, &rel)?;
            if !path.is_file() {
                bail!("source is not a regular file: {}", path.display());
            }
            checks.push((rel, files::file_hash(&path)?));
        }
        Ok((files::digest_record(&checks)?, !checks.is_empty()))
    }

    fn component(&self, path: &Path) -> Result<(PathBuf, Revision)> {
        let parts: Vec<_> = files::relative(path)?.iter().collect();
        let index = if parts.get(2).is_some_and(|p| *p == "variants") {
            4
        } else {
            2
        };
        if parts.len() <= index + 2 || parts[index] != "versions" {
            bail!(
                "dependency needs a pinned version and file: {}",
                path.display()
            );
        }
        let design: PathBuf = parts[..index].iter().collect();
        let revision = self.revision(
            &design,
            parts[index + 1].to_str().context("invalid revision")?,
        )?;
        if !files::plain(&self.root, path)?.is_file() {
            bail!("dependency is not a regular file: {}", path.display());
        }
        Ok((design, revision))
    }

    fn check_firmware(&self, pin: &Firmware, require_commit: bool) -> Result<()> {
        if !files::relative(&pin.repo)?.starts_with("firmware") {
            bail!(
                "firmware repository must be under firmware/: {}",
                pin.repo.display()
            );
        }
        let repo = files::plain(&self.root, &pin.repo)?;
        let Some(commit) = &pin.commit else {
            if require_commit {
                bail!(
                    "firmware needs a commit before freezing: {}",
                    pin.repo.display()
                );
            }
            return Ok(());
        };
        if ![40, 64].contains(&commit.len()) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("firmware requires a full commit ID: {commit}");
        }
        if Path::new(&git(&repo, &["rev-parse", "--show-toplevel"])?).canonicalize()? != repo
            || git(&repo, &["cat-file", "-t", commit])? != "commit"
        {
            bail!("invalid firmware pin: {}@{commit}", pin.repo.display());
        }
        Ok(())
    }

    pub fn set_dependencies(
        &self,
        design: &Path,
        targets: Vec<PathBuf>,
        extra_inputs: Vec<PathBuf>,
        firmware: Option<Vec<Firmware>>,
    ) -> Result<()> {
        let (rev, mut record) = self.editable(design)?;
        let firmware = firmware.unwrap_or_else(|| {
            record
                .dependency_check
                .as_ref()
                .map(|d| d.firmware.clone())
                .unwrap_or_default()
        });
        for target in &targets {
            let (_, dep) = self.component(target)?;
            if dep.path == rev.path {
                bail!(
                    "dependency points to the same revision: {}",
                    target.display()
                );
            }
        }
        for pin in &firmware {
            self.check_firmware(pin, false)?;
        }
        let (source, _) = self.sources(&rev, &extra_inputs)?;
        record.dependency_check = Some(Dependencies {
            source,
            targets,
            extra_inputs,
            firmware,
        });
        self.store(design, &rev.id, &record)
    }

    fn check_dependencies(
        &self,
        rev: &Revision,
        record: &Record,
        require_frozen: bool,
    ) -> Result<()> {
        let mut visited = BTreeSet::from([rev.path.clone()]);
        self.check_dependency_tree(rev, record, require_frozen, &mut visited)
    }

    fn check_dependency_tree(
        &self,
        rev: &Revision,
        record: &Record,
        require_frozen: bool,
        visited: &mut BTreeSet<PathBuf>,
    ) -> Result<()> {
        let check = record.dependency_check.as_ref();
        // Frozen revisions have already been checked against the sealed tree and record.
        // Keep their source check valid when a newer hw recognizes additional file formats.
        if record.frozen.is_none() {
            let extra = check.map(|d| d.extra_inputs.as_slice()).unwrap_or(&[]);
            let (current, has_sources) = self.sources(rev, extra)?;
            match check {
                Some(check) if current != check.source => {
                    bail!("stale dependency check; inspect native references and run hw deps set");
                }
                None if has_sources => {
                    bail!("unchecked native references; inspect them and run hw deps set");
                }
                _ => {}
            }
        }
        let Some(check) = check else { return Ok(()) };
        for path in &check.targets {
            let (design, dep) = self.component(path)?;
            if dep.path == rev.path {
                bail!("dependency points to the same revision: {}", path.display());
            }
            if require_frozen && visited.insert(dep.path.clone()) {
                let dependency = self.record(&design, &dep.id)?;
                if dependency.frozen.as_ref() != Some(&self.seal(&dep, &dependency)?) {
                    bail!("dependency must be frozen and intact: {}", path.display());
                }
                self.check_dependency_tree(&dep, &dependency, true, visited)?;
            }
        }
        for pin in &check.firmware {
            self.check_firmware(pin, require_frozen)?;
        }
        Ok(())
    }

    fn render_digest(&self, rev: &Revision, record: &Record) -> Result<String> {
        let empty = Vec::new();
        let (extra, deps) = record
            .dependency_check
            .as_ref()
            .map(|r| (&r.extra_inputs, &r.targets))
            .unwrap_or((&empty, &empty));
        let content = self.sources(rev, extra)?.0;
        let mut seen = BTreeMap::new();
        let mut pending = deps.clone();
        while let Some(path) = pending.pop() {
            if seen.contains_key(&path) {
                continue;
            }
            let (design, dep) = self.component(&path)?;
            seen.insert(path.clone(), files::file_hash(&self.root.join(path))?);
            if let Some(record) = self.record(&design, &dep.id)?.dependency_check {
                pending.extend(record.targets);
            }
        }
        files::digest_record((content, seen))
    }

    pub fn render_source(&self, design: &Path) -> Result<String> {
        let (rev, record) = self.editable(design)?;
        self.render_digest(&rev, &record)
    }

    fn output_path(name: &Path) -> Result<PathBuf> {
        let count = files::relative(name)?.components().count();
        let path = if count == 1 {
            Path::new("renders").join(name)
        } else {
            name.into()
        };
        let folder = path.parent().unwrap();
        if count > 2
            || ![
                "renders",
                "drawings",
                "manufacturing",
                "simulations",
                "exports",
                "documentation",
            ]
            .iter()
            .any(|d| folder == Path::new(d))
        {
            bail!("output must be a filename in a design deliverables folder");
        }
        if folder == Path::new("renders")
            && !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| matches!(ext, "png" | "jpg" | "jpeg" | "webp"))
        {
            bail!("render needs a PNG, JPEG or WebP filename");
        }
        Ok(path)
    }

    pub fn publish_output(
        &self,
        design: &Path,
        name: &Path,
        staged: &Path,
        source: &str,
    ) -> Result<()> {
        let (rev, mut record) = self.editable(design)?;
        let target = Self::output_path(name)?;
        if !files::relative(staged)?.starts_with("agent") {
            bail!("stage the generated output under agent/");
        }
        let staged = files::plain(&self.root, staged)?;
        if !staged.is_file() || staged.metadata()?.len() == 0 {
            bail!("staged output must be a nonempty file");
        }
        if source != self.render_digest(&rev, &record)? {
            bail!("design changed during rendering");
        }
        let old = record.outputs.get(&target);
        if let Some(path) = optional_file(&rev.path, &target)? {
            let current = files::file_hash(&path)?;
            if !old.is_some_and(|o| o.content == current) {
                bail!(
                    "refusing to overwrite an unmanaged or modified output: {}",
                    path.display()
                );
            }
        }
        let dir = files::directories(&rev.path, target.parent().unwrap())?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        io::copy(&mut File::open(staged)?, &mut tmp)?;
        tmp.as_file().sync_all()?;
        let content = files::file_hash(tmp.path())?;
        if source != self.render_digest(&rev, &record)? {
            bail!("design changed during rendering");
        }
        let previous = record.clone();
        let record_path = Self::record_path(design, &rev.id);
        let previously_stored = optional_file(&self.root, &record_path)?.is_some();
        record.outputs.insert(
            target.clone(),
            Output {
                source: source.into(),
                content,
            },
        );
        // If publication is interrupted after the record is saved, validation sees the missing or different file.
        self.store(design, &rev.id, &record)?;
        if let Err(error) = tmp.persist(rev.path.join(target)) {
            if previously_stored {
                self.store(design, &rev.id, &previous)?;
            } else {
                fs::remove_file(self.root.join(record_path))?;
            }
            return Err(error.into());
        }
        Ok(())
    }

    pub fn retire_output(&self, design: &Path, name: &Path) -> Result<()> {
        let (rev, mut record) = self.editable(design)?;
        let rel = Self::output_path(name)?;
        let output = record
            .outputs
            .remove(&rel)
            .context("output is not registered")?;
        if let Some(file) = optional_file(&rev.path, &rel)? {
            if files::file_hash(&file)? != output.content {
                bail!("registered output was modified outside hw");
            }
            fs::remove_file(file)?;
        }
        self.store(design, &rev.id, &record)
    }

    fn check_outputs(&self, rev: &Revision, record: &Record) -> Result<()> {
        if record.frozen.is_some() || record.outputs.is_empty() {
            return Ok(());
        }
        let current = self.render_digest(rev, record)?;
        for (rel, output) in &record.outputs {
            if *rel != Self::output_path(rel)? {
                bail!("invalid managed output path: {}", rel.display());
            }
            let file = optional_file(&rev.path, rel)?
                .with_context(|| format!("missing generated output: {}", rel.display()))?;
            if files::file_hash(&file)? != output.content {
                bail!("changed generated output: {}", rel.display());
            }
            if output.source != current {
                bail!("stale generated output: {}", rel.display());
            }
        }
        Ok(())
    }

    pub fn clean(&self, design: Option<&Path>, apply: bool) -> Result<Vec<PathBuf>> {
        let designs = match design {
            Some(path) => vec![path.to_owned()],
            None => self.designs()?,
        };
        let mut candidates = Vec::new();
        for design in designs {
            let rev = self.latest(&design)?;
            let record = self.record(&design, &rev.id)?;
            if record.outputs.is_empty() || record.frozen.is_some() || self.archived(&design)? {
                continue;
            }
            let current = self.render_digest(&rev, &record).ok();
            for (rel, output) in &record.outputs {
                if *rel != Self::output_path(rel)? {
                    bail!("invalid managed output path: {}", rel.display());
                }
                if current.as_deref() == Some(output.source.as_str()) {
                    continue;
                }
                if let Some(path) = optional_file(&rev.path, rel)? {
                    if files::file_hash(&path)? == output.content {
                        candidates.push(path);
                    }
                }
            }
        }
        if apply {
            for path in &candidates {
                fs::remove_file(path)?;
            }
        }
        candidates
            .iter()
            .map(|p| Ok(p.strip_prefix(&self.root)?.to_owned()))
            .collect()
    }

    fn freeze_revision(
        &self,
        design: &Path,
        rev: &Revision,
        record: &Record,
    ) -> Result<Vec<(PathBuf, u32)>> {
        self.check_dependencies(rev, record, true)?;
        self.check_outputs(rev, record)?;
        let mut frozen = record.clone();
        frozen.frozen = Some(self.seal(rev, record)?);
        let mut permissions = Vec::new();
        for e in files::entries(&rev.path, &|_| false)?.into_iter().rev() {
            if !e.metadata.is_symlink() {
                permissions.push((rev.path.join(&e.path), e.mode()));
            }
        }
        use std::os::unix::fs::PermissionsExt;
        permissions.push((
            rev.path.clone(),
            rev.path.metadata()?.permissions().mode() & 0o777,
        ));
        let result = (|| {
            for (p, mode) in &permissions {
                files::set_mode(p, mode & !0o222)?;
            }
            if frozen.frozen != Some(self.seal(rev, record)?) {
                bail!("revision changed during freeze");
            }
            self.store(design, &rev.id, &frozen)
        })();
        if result.is_err() {
            Self::restore_permissions(&permissions)?;
        }
        result.map(|()| permissions)
    }

    fn restore_permissions(permissions: &[(PathBuf, u32)]) -> Result<()> {
        for (path, mode) in permissions.iter().rev() {
            files::set_mode(path, *mode)?;
        }
        Ok(())
    }

    pub fn freeze(&self, design: &Path) -> Result<String> {
        let rev = self.latest(design)?;
        let record = self.record(design, &rev.id)?;
        if let Some(expected) = &record.frozen {
            if expected != &self.seal(&rev, &record)? {
                bail!("frozen revision fingerprint mismatch");
            }
        } else {
            self.freeze_revision(design, &rev, &record)?;
        }
        Ok(rev.id)
    }

    pub fn new_version(&self, design: &Path) -> Result<String> {
        if self.archived(design)? {
            bail!("design is archived");
        }
        let rev = self.latest(design)?;
        let record = self.record(design, &rev.id)?;
        if let Some(expected) = &record.frozen {
            if expected != &self.seal(&rev, &record)? {
                bail!("frozen revision fingerprint mismatch");
            }
        }
        let max = self
            .versions(design)?
            .iter()
            .map(|id| version_id(id))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .max()
            .context("no revisions")?;
        let id = format!(
            "v{:03}",
            max.checked_add(1).context("revision limit reached")?
        );
        let stage = self.stage()?;
        let staged_rev = stage.path().join("revision");
        fs::create_dir(&staged_rev)?;
        files::copy_tree(&rev.path, &staged_rev)?;
        let staged_link = stage.path().join("latest");
        let relative = Path::new("versions").join(&id);
        symlink(&relative, &staged_link)?;
        let dest = self.location(design)?.join(&relative);
        let dest_record = Self::record_path(design, &id);
        if files::exists(&dest) || optional_file(&self.root, &dest_record)?.is_some() {
            bail!("new revision already exists: {id}");
        }
        if self.seal(&rev, &record)?
            != self.seal(
                &Revision {
                    path: staged_rev.clone(),
                    id: id.clone(),
                },
                &record,
            )?
        {
            bail!("revision changed while it was being copied");
        }
        let mut next_record = record.clone();
        next_record.frozen = None;
        let old_record = Self::record_path(design, &rev.id);
        let had_old_record = optional_file(&self.root, &old_record)?.is_some();
        self.store(design, &id, &next_record)?;
        let mut changed_modes = None;
        let result = (|| {
            fs::rename(&staged_rev, &dest)?;
            if record.frozen.is_none() {
                changed_modes = Some(self.freeze_revision(design, &rev, &record)?);
            }
            fs::rename(staged_link, self.root.join(design).join("latest"))?;
            Ok(())
        })();
        if result.is_err() {
            if let Some(permissions) = changed_modes {
                Self::restore_permissions(&permissions)?;
                if had_old_record {
                    self.store(design, &rev.id, &record)?;
                } else {
                    fs::remove_file(self.root.join(old_record))?;
                }
            }
            if files::exists(&dest) {
                fs::remove_dir_all(&dest)?;
            }
            fs::remove_file(self.root.join(dest_record))?;
        }
        result.map(|()| id)
    }

    pub fn verify_firmware(&self) -> Result<()> {
        for design in self.designs()? {
            for id in self.versions(&design)? {
                let record = self.record(&design, &id)?;
                if let Some(deps) = record.dependency_check {
                    for pin in &deps.firmware {
                        self.check_firmware(pin, record.frozen.is_some())?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn archive(&self, design: &Path) -> Result<()> {
        self.freeze(design)?;
        let path = Path::new("agent/hw").join(design).join("archived");
        let parent = files::directories(&self.root, path.parent().unwrap())?;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(parent.join("archived"))
        {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && self.archived(design)? => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn status(&self) -> Result<Vec<String>> {
        let mut status = Vec::new();
        for design in self.designs()? {
            let rev = self.latest(&design)?;
            let record = self.record(&design, &rev.id)?;
            let state = if self.archived(&design)? {
                "archived"
            } else if record.frozen.is_some() {
                "frozen"
            } else {
                "editable"
            };
            status.push(format!("{} {} ({state})", design.display(), rev.id));
            if let Some(deps) = record.dependency_check {
                for pin in deps.firmware {
                    status.push(format!(
                        "  firmware {}@{}",
                        pin.repo.display(),
                        pin.commit.as_deref().unwrap_or("uncommitted")
                    ));
                }
            }
        }
        Ok(status)
    }

    pub fn validate(&self) -> Result<Vec<String>> {
        let mut issues = Vec::new();
        for design in self.designs()? {
            let latest = match self.latest(&design) {
                Ok(rev) => rev,
                Err(error) => {
                    issues.push(format!("{}: {error:#}", design.display()));
                    continue;
                }
            };
            for id in self.versions(&design)? {
                let r = (|| {
                    let rev = self.revision(&design, &id)?;
                    let record = self.record(&design, &id)?;
                    let frozen = record.frozen.is_some();
                    if let Some(expected) = &record.frozen {
                        if expected != &self.seal(&rev, &record)? {
                            bail!("frozen revision fingerprint mismatch");
                        }
                    } else if id != latest.id || self.archived(&design)? {
                        bail!("historical or archived revision has no freeze record");
                    } else {
                        self.contents(&rev)?;
                    }
                    self.check_dependencies(&rev, &record, frozen)?;
                    self.check_outputs(&rev, &record)
                })();
                if let Err(error) = r {
                    issues.push(format!("{} {id}: {error:#}", design.display()));
                }
            }
        }
        Ok(issues)
    }
}
