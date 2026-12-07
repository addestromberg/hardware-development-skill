use crate::{
    files,
    workspace::{git, slug, Workspace},
};
use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const IGNORE: &str = r#"# Local tooling, credentials and scratch files
/.aws/
/.codex/
/.codex-attachments/
/.ssh/
.git-credentials
.netrc
/agent/tmp/
/agent/cache/
/agent/logs/
/agent/hw/tmp/
.env
.env.*
!.env.example
*.pem
*.key
*.p12
.DS_Store

# Link firmware repos explicitly with hw firmware add.
/firmware/*/
"#;

const ATTRIBUTES: &str = r#"# Keep the bytes used by hw revision fingerprints.
* -text
*.json diff
*.sc diff=solidcraft
*.scprt diff=solidcraft
*.scasm diff=solidcraft
*.solidcraft diff=solidcraft
*.scdwg diff=solidcraft
*.scdwgt diff=solidcraft
"#;

fn init_git(path: &Path) -> Result<()> {
    git(
        path,
        &[
            "init",
            "--quiet",
            "--initial-branch=main",
            "--object-format=sha1",
            "--template=",
        ],
    )?;
    Ok(())
}

pub fn init_project(path: &Path) -> Result<()> {
    init_git(path)?;
    fs::write(path.join(".gitignore"), IGNORE)?;
    fs::write(path.join(".gitattributes"), ATTRIBUTES)?;
    Ok(())
}

fn firmware_path(name: &str) -> Result<PathBuf> {
    slug(name)?;
    Ok(Path::new("firmware").join(name))
}

fn refuse_tracked_path(root: &Path, path: &str) -> Result<()> {
    if !git(root, &["ls-files", "--stage", "--", path])?.is_empty() {
        bail!("workspace Git already tracks {path}");
    }
    Ok(())
}

pub fn new_firmware(workspace: &Workspace, name: &str) -> Result<PathBuf> {
    let relative = firmware_path(name)?;
    let path = workspace.root.join(&relative);
    if files::exists(&path) {
        bail!("firmware path already exists: {}", relative.display());
    }
    let parent = files::directories(&workspace.root, Path::new("firmware"))?;
    let staging = tempfile::tempdir_in(parent)?;
    init_git(staging.path())?;
    fs::write(
        staging.path().join("README.md"),
        format!("# {name} firmware\n"),
    )?;
    if files::exists(&workspace.root.join(".git")) {
        let rel = relative.to_str().context("firmware path is not UTF-8")?;
        refuse_tracked_path(&workspace.root, rel)?;
        let directory = format!("{rel}/");
        if git(
            &workspace.root,
            &["check-ignore", "--no-index", "--quiet", "--", &directory],
        )
        .is_err()
        {
            let info = files::directories(&workspace.root, Path::new(".git/info"))?;
            let exclude = info.join("exclude");
            if files::exists(&exclude) && !exclude.symlink_metadata()?.is_file() {
                bail!("expected a regular Git exclude file: {}", exclude.display());
            }
            writeln!(
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(exclude)?,
                "\n/{directory}"
            )?;
        }
    }
    fs::rename(staging.path(), &path)?;
    Ok(relative)
}

pub fn add_firmware(workspace: &Workspace, name: &str, remote: &str) -> Result<PathBuf> {
    let relative = firmware_path(name)?;
    let root = &workspace.root;
    if !files::exists(&root.join(".git")) {
        bail!("initialize Git at the workspace root before linking a firmware submodule");
    }
    let rel = relative.to_str().context("firmware path is not UTF-8")?;
    refuse_tracked_path(root, rel)?;
    files::directories(root, Path::new("firmware"))?;
    let path = root.join(&relative);
    if files::exists(&path) {
        let repo = files::plain(root, &relative)?;
        if !repo.is_dir()
            || !repo
                .join(".git")
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
            || Path::new(&git(&repo, &["rev-parse", "--show-toplevel"])?).canonicalize()? != repo
        {
            bail!("expected a standalone Git checkout at {rel}");
        }
        git(&repo, &["rev-parse", "--verify", "HEAD^{commit}"])
            .with_context(|| format!("commit the firmware at {rel} before linking it"))?;
    }

    // Only override the firmware ignore rule. Refuse existing index entries and module stores above.
    let git_path = git(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            &format!("modules/{rel}"),
        ],
    )?;
    if files::exists(Path::new(&git_path)) {
        bail!("a Git module store already exists for {rel}");
    }
    // Use the user's Git authentication for the remote.
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["submodule", "add", "--force", "--", remote, rel])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .context("running git submodule add")?;
    if !status.success() {
        bail!("could not add firmware submodule {rel}");
    }
    Ok(relative)
}
