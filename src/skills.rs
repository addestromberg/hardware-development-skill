use crate::{files, workspace};
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

const NAME: &str = "hw-workspace";
const CONTENTS: &[(&str, &[u8])] = &[
    (
        "SKILL.md",
        include_bytes!("../skills/hw-workspace/SKILL.md"),
    ),
    (
        "project-agents.md",
        include_bytes!("../skills/hw-workspace/project-agents.md"),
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
        for (name, contents) in CONTENTS {
            let rel = Path::new(NAME).join(name);
            let matches = files::plain(&dir, &rel).is_ok_and(|path| {
                path.is_file() && fs::read(path).is_ok_and(|bytes| bytes == *contents)
            });
            if !matches {
                bail!("an existing skill at {} differs from the bundled skill; move it aside to install this copy", destination.display());
            }
        }
        println!("Already installed {}", destination.display());
        return Ok(());
    }

    let staging = tempfile::tempdir_in(&dir)?;
    for (name, contents) in CONTENTS {
        fs::write(staging.path().join(name), contents)?;
    }
    fs::rename(staging.path(), &destination)
        .with_context(|| format!("installing {}", destination.display()))?;
    println!("Installed {}", destination.display());
    Ok(())
}
