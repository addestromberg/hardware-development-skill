use anyhow::{bail, Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

pub fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

pub fn relative(path: &Path) -> Result<&Path> {
    let name = path.to_str().context("path must be UTF-8")?;
    if name.is_empty()
        || name.contains(['\\', ':', '\n', '\r'])
        || name
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        || !path.components().all(|p| matches!(p, Component::Normal(_)))
    {
        bail!("expected a workspace-relative path: {}", path.display());
    }
    Ok(path)
}

pub fn plain(root: &Path, path: &Path) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    for component in relative(path)?.components() {
        current.push(component);
        let meta = current
            .symlink_metadata()
            .with_context(|| format!("missing {}", current.display()))?;
        if meta.is_symlink() {
            bail!("unexpected symbolic link: {}", current.display());
        }
    }
    Ok(current)
}

pub fn directories(root: &Path, path: &Path) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    for component in relative(path)?.components() {
        current.push(component);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if !current.symlink_metadata()?.is_dir() {
                    bail!("expected a directory: {}", current.display());
                }
            }
            Err(e) => return Err(e).with_context(|| format!("creating {}", current.display())),
        }
    }
    Ok(current)
}

pub fn link_target(path: &Path, target: &Path) -> Result<PathBuf> {
    let mut result = path
        .parent()
        .context("link must have a parent")?
        .to_path_buf();
    for c in target.components() {
        match c {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {}
            Component::ParentDir if result.pop() => {}
            _ => bail!(
                "link escapes its root: {} -> {}",
                path.display(),
                target.display()
            ),
        }
    }
    Ok(result)
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    serde_json::from_reader(file).with_context(|| format!("reading {}", path.display()))
}

pub fn write_json<T: Serialize>(path: &Path, item: &T) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("missing directory")?)?;
    serde_json::to_writer_pretty(&mut tmp, item)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

pub fn file_hash(path: &Path) -> Result<String> {
    digest_reader(File::open(path).with_context(|| format!("opening {}", path.display()))?)
}

pub fn digest_reader(mut reader: impl Read) -> Result<String> {
    let mut digest = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Ok(format!("{:x}", digest.finalize()));
        }
        digest.update(&buf[..n]);
    }
}

pub fn digest_record(record: impl Serialize) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&record)?)
    ))
}

pub struct Entry {
    pub path: PathBuf,
    pub metadata: fs::Metadata,
}

impl Entry {
    pub fn mode(&self) -> u32 {
        self.metadata.permissions().mode() & 0o777
    }
}

pub fn entries(root: &Path, skip: &impl Fn(&Path) -> bool) -> Result<Vec<Entry>> {
    fn walk(
        root: &Path,
        path: &Path,
        result: &mut Vec<Entry>,
        skip: &impl Fn(&Path) -> bool,
    ) -> Result<()> {
        let children = fs::read_dir(root.join(path))?.collect::<io::Result<Vec<_>>>()?;
        let mut children = children;
        children.sort_by_key(|child| child.file_name());
        for child in children {
            let rel = path.join(child.file_name());
            if skip(&rel) {
                continue;
            }
            relative(&rel)?;
            let metadata = child.path().symlink_metadata()?;
            if !metadata.is_dir() && !metadata.is_file() && !metadata.is_symlink() {
                bail!("unsupported filesystem entry: {}", child.path().display());
            }
            let is_dir = metadata.is_dir();
            result.push(Entry {
                path: rel.clone(),
                metadata,
            });
            if is_dir {
                walk(root, &rel, result, skip)?;
            }
        }
        Ok(())
    }
    let mut result = Vec::new();
    walk(root, Path::new(""), &mut result, skip)?;
    Ok(result)
}

pub fn set_mode(path: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(path, Permissions::from_mode(mode & 0o777))?;
    Ok(())
}

pub fn copy_tree(source: &Path, to: &Path) -> Result<()> {
    for entry in entries(source, &|_| false)? {
        let from = source.join(&entry.path);
        let dest = to.join(&entry.path);
        if entry.metadata.is_dir() {
            fs::create_dir(dest)?;
        } else if entry.metadata.is_symlink() {
            let target = fs::read_link(from)?;
            link_target(&entry.path, &target)?;
            std::os::unix::fs::symlink(target, dest)?;
        } else {
            fs::copy(from, &dest)?;
            set_mode(&dest, entry.mode() | 0o200)?;
        }
    }
    Ok(())
}
