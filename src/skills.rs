use crate::{files, workspace};
use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const NAME: &str = "hw-workspace";

// Recognize earlier stock installations and preserve locally edited instructions.
const CONTENTS: &[(&str, &[u8], &[&str])] = &[
    (
        "SKILL.md",
        include_bytes!("../skills/hw-workspace/SKILL.md"),
        &[
            "c52a1a01918f9757e26f0051f41b362ae367e8d92e82ebe7b970229758409506",
            "aa354510d0a4d1d7c786ec7bcf0fddf15d190bb683540321f8533032f014be20",
            "3bf82bb4ad2c21a8fc2683dd48b20e1f867ddae4e7323a1b771b0b7e0a25c492",
        ],
    ),
    (
        "project-agents.md",
        include_bytes!("../skills/hw-workspace/project-agents.md"),
        &[
            "312d6717c2ac7d6d94498088368d43e8efa17eacee7363183a289f1ed88cc05d",
            "1157826d4bb9fce05b509ce0b9ee179c1c2ac3486346b72c3a6ce21a19b09865",
        ],
    ),
];

const PREVIOUS_PROJECT_AGENTS: &[&str] = &[
    "a0264ec7e972f3612a94d4c655a901ddbf12b947f61f53ff3cd55f1861c51030",
    "31eff2b3ca09652f2007177065d32d5955b06ed5c4ebb6e2f8e793cf7db30d8d",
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
        refresh(&destination)?;
    } else {
        let staging = tempfile::tempdir_in(&dir)?;
        for (name, contents, _) in CONTENTS {
            fs::write(staging.path().join(name), contents)?;
        }
        fs::rename(staging.path(), &destination)
            .with_context(|| format!("installing {}", destination.display()))?;
        println!("Installed {}", destination.display());
    }
    if !user {
        refresh_project_agents(&root)?;
    }
    Ok(())
}

fn refresh_project_agents(root: &Path) -> Result<()> {
    let path = files::plain(root, Path::new("AGENTS.md"))?;
    if PREVIOUS_PROJECT_AGENTS.contains(&files::file_hash(&path)?.as_str()) {
        let mut staging = tempfile::NamedTempFile::new_in(root)?;
        staging
            .as_file()
            .set_permissions(fs::metadata(&path)?.permissions())?;
        staging.write_all(workspace::project_agents().as_bytes())?;
        staging
            .persist(&path)
            .with_context(|| format!("updating {}", path.display()))?;
        println!("Updated {}", path.display());
    }
    Ok(())
}

fn refresh(destination: &Path) -> Result<()> {
    let mut pending = Vec::new();
    for (name, contents, previous_hashes) in CONTENTS {
        let rel = Path::new(name);
        let installed = files::plain(destination, rel)
            .ok()
            .filter(|p| p.is_file())
            .and_then(|p| fs::read(p).ok());
        match installed {
            Some(bytes) if bytes == *contents => {}
            Some(bytes) if previous_hashes.contains(&files::digest_reader(bytes.as_slice())?.as_str()) => {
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
