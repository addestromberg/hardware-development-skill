use crate::{files, workspace};
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

const NAME: &str = "hw-workspace";

// Recognize the unmodified files shipped in v0.1.0 without keeping a second copy of the skill.
const CONTENTS: &[(&str, &[u8], &str)] = &[
    (
        "SKILL.md",
        include_bytes!("../skills/hw-workspace/SKILL.md"),
        "c52a1a01918f9757e26f0051f41b362ae367e8d92e82ebe7b970229758409506",
    ),
    (
        "project-agents.md",
        include_bytes!("../skills/hw-workspace/project-agents.md"),
        "312d6717c2ac7d6d94498088368d43e8efa17eacee7363183a289f1ed88cc05d",
    ),
];

pub fn install(user: bool) -> Result<()> {
    let project;
    let root = if user {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        if !home.is_absolute() {
            bail!("HOME must be an absolute path for a user skill install");
        }
        home.canonicalize().context("opening the home directory")?
    } else {
        project = workspace::Workspace::discover(&std::env::current_dir()?)?;
        project.root.clone()
    };
    let dir = files::directories(&root, Path::new(".agents/skills"))?;
    let _lock = workspace::lock(&dir)?;
    let destination = dir.join(NAME);
    if files::exists(&destination) {
        files::plain(&dir, Path::new(NAME))?;
        return refresh(&destination);
    }

    let staging = tempfile::tempdir_in(&dir)?;
    for (name, contents, _) in CONTENTS {
        fs::write(staging.path().join(name), contents)?;
    }
    fs::rename(staging.path(), &destination)
        .with_context(|| format!("installing {}", destination.display()))?;
    println!("Installed {}", destination.display());
    Ok(())
}

fn refresh(destination: &Path) -> Result<()> {
    let mut pending = Vec::new();
    for (name, contents, v010_hash) in CONTENTS {
        let rel = Path::new(name);
        let installed = files::plain(destination, rel)
            .ok()
            .filter(|p| p.is_file())
            .and_then(|p| fs::read(p).ok());
        match installed {
            Some(bytes) if bytes == *contents => {}
            Some(bytes) if files::digest_reader(bytes.as_slice())? == *v010_hash => {
                pending.push((name, contents));
            }
            _ => bail!(
                "an existing skill at {} differs from the bundled skill; move it aside to install this copy",
                destination.display()
            ),
        }
    }

    if pending.is_empty() {
        println!("Already installed {}", destination.display());
        return Ok(());
    }

    let staging = tempfile::tempdir_in(destination)?;
    for (name, contents) in &pending {
        fs::write(staging.path().join(name), contents)?;
    }
    for (name, _) in pending {
        fs::rename(staging.path().join(name), destination.join(name))
            .with_context(|| format!("updating {}", destination.join(name).display()))?;
    }
    println!("Updated {}", destination.display());
    Ok(())
}
