#[cfg(not(unix))]
compile_error!("hw currently requires a Unix filesystem with relative symbolic links");

mod bundle;
mod files;
mod git_setup;
mod prereq;
mod skills;
mod workspace;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use workspace::{Firmware, Workspace};

#[derive(Parser)]
#[command(version, about = "Manage a filesystem-first hardware workspace")]
struct Cli {
    #[command(subcommand)]
    command: Operation,
}

#[derive(Subcommand)]
enum Operation {
    /// Create a workspace and initialize Git.
    Init {
        project: PathBuf,
        /// Create a filesystem-only workspace.
        #[arg(long)]
        no_git: bool,
    },
    /// Check devbox tools, tested versions, and optional Codex MCP servers.
    Prereq {
        /// Output the inventory as JSON for agents and scripts.
        #[arg(long)]
        json: bool,
    },
    /// Install Codex skills bundled with this binary.
    Skills {
        #[command(subcommand)]
        command: Skills,
    },
    /// Manage mechanical or electrical designs.
    Design {
        #[command(subcommand)]
        command: Design,
    },
    /// Freeze a revision or make an explicit new revision.
    Version {
        #[command(subcommand)]
        command: Version,
    },
    /// Create an independently versioned alternative design.
    Variant {
        #[command(subcommand)]
        command: Variant,
    },
    /// Create and link firmware repositories.
    Firmware {
        #[command(subcommand)]
        command: FirmwareRepo,
    },
    /// List active revisions and firmware pins.
    Status,
    /// Check revision links, fingerprints, dependencies, and tracked outputs.
    Validate,
    /// List stale managed outputs or remove them with --apply.
    Clean {
        design: Option<PathBuf>,
        #[arg(long, conflicts_with = "apply")]
        dry_run: bool,
        #[arg(long)]
        apply: bool,
    },
    /// Freeze and archive a design in place so component pins keep working.
    Archive { design: PathBuf },
    /// Create a local ZIP continuation bundle.
    Export { zip: PathBuf },
    /// Restore a ZIP or extracted bundle into a new workspace directory.
    Restore {
        bundle: PathBuf,
        destination: PathBuf,
    },
    /// Record dependencies after checking the native design references.
    Deps {
        #[command(subcommand)]
        command: Deps,
    },
    /// Track and publish current generated deliverables.
    #[command(visible_alias = "render")]
    Output {
        #[command(subcommand)]
        command: Generated,
    },
}

#[derive(Subcommand)]
enum Skills {
    /// Install the bundled skill for this workspace, or for your user account.
    Install {
        #[arg(long, help = "Install to ~/.agents/skills for all projects")]
        user: bool,
    },
}

#[derive(Subcommand)]
enum Design {
    New { kind: String, name: String },
}

#[derive(Subcommand)]
enum Version {
    Freeze { design: PathBuf },
    New { design: PathBuf },
}

#[derive(Subcommand)]
enum Variant {
    New { design: PathBuf, name: String },
}

#[derive(Subcommand)]
enum FirmwareRepo {
    /// Initialize an independent local Git repository under firmware/.
    New { name: String },
    /// Clone or register a firmware Git repository as a workspace submodule.
    Add { name: String, remote: String },
}

#[derive(Subcommand)]
enum Deps {
    /// Check off native references and declare zero or more exact targets.
    Set {
        design: PathBuf,
        targets: Vec<PathBuf>,
        #[arg(
            long = "input",
            help = "Additional revision-relative native source to fingerprint"
        )]
        inputs: Vec<PathBuf>,
        #[arg(
            long = "firmware",
            help = "Firmware repo or firmware/repo@full-commit-id"
        )]
        firmware: Vec<String>,
        #[arg(long, conflicts_with = "firmware")]
        clear_firmware: bool,
    },
}

#[derive(Subcommand)]
enum Generated {
    /// Print the source fingerprint to capture before generating an output.
    Source { design: PathBuf },
    /// Publish a deliverable staged under agent/ if its source is still current.
    Publish {
        design: PathBuf,
        filename: PathBuf,
        staged: PathBuf,
        #[arg(long)]
        source: String,
    },
    /// Retire a previously registered deliverable.
    Retire { design: PathBuf, filename: PathBuf },
}

fn firmware_pins(values: Vec<String>) -> Result<Vec<Firmware>> {
    values
        .into_iter()
        .map(|value| {
            let (repo, commit) = value
                .split_once('@')
                .map_or((value.as_str(), None), |(path, id)| {
                    (path, Some(id.to_owned()))
                });
            if repo.is_empty() || commit.as_deref() == Some("") {
                bail!("invalid firmware association: {value}");
            }
            Ok(Firmware {
                repo: repo.into(),
                commit,
            })
        })
        .collect()
}

fn single_component(name: &str) -> Result<()> {
    if files::relative(std::path::Path::new(name))?
        .components()
        .count()
        != 1
    {
        bail!("expected a single name: {name}");
    }
    Ok(())
}

fn run(cli: Cli) -> Result<ExitCode> {
    let command = match cli.command {
        Operation::Init { project, no_git } => {
            workspace::init(&project, !no_git)?;
            println!("Initialized {}", project.display());
            return Ok(ExitCode::SUCCESS);
        }
        Operation::Restore {
            bundle,
            destination,
        } => {
            let issues = bundle::restore(&bundle, &destination)?;
            println!("Restored {}", destination.display());
            for issue in &issues {
                eprintln!("{issue}");
            }
            return Ok(if issues.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        Operation::Prereq { json } => {
            let cwd = std::env::current_dir()?;
            let root = Workspace::find_root(&cwd)?.unwrap_or(cwd);
            let report = prereq::collect(&root);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                report.print();
            }
            return Ok(ExitCode::SUCCESS);
        }
        Operation::Skills {
            command: Skills::Install { user },
        } => {
            skills::install(user)?;
            return Ok(ExitCode::SUCCESS);
        }
        other => other,
    };
    let workspace = Workspace::discover(&std::env::current_dir()?)?;
    match command {
        Operation::Design {
            command: Design::New { kind, name },
        } => {
            single_component(&kind)?;
            single_component(&name)?;
            let path = PathBuf::from(kind).join(name);
            workspace.create(&path)?;
            println!("Created {} v001", path.display());
        }
        Operation::Variant {
            command: Variant::New { design, name },
        } => {
            single_component(&name)?;
            let path = design.join("variants").join(name);
            workspace.create(&path)?;
            println!("Created {} v001", path.display());
        }
        Operation::Version {
            command: Version::Freeze { design },
        } => {
            println!("Frozen {} {}", design.display(), workspace.freeze(&design)?);
        }
        Operation::Version {
            command: Version::New { design },
        } => {
            println!(
                "Created {} {}",
                design.display(),
                workspace.new_version(&design)?
            );
        }
        Operation::Firmware {
            command: FirmwareRepo::New { name },
        } => {
            println!(
                "Initialized {}",
                git_setup::new_firmware(&workspace, &name)?.display()
            );
        }
        Operation::Firmware {
            command: FirmwareRepo::Add { name, remote },
        } => {
            println!(
                "Linked {}",
                git_setup::add_firmware(&workspace, &name, &remote)?.display()
            );
        }
        Operation::Status => {
            for line in workspace.status()? {
                println!("{line}");
            }
        }
        Operation::Validate => {
            let issues = workspace.validate()?;
            if !issues.is_empty() {
                for issue in issues {
                    eprintln!("{issue}");
                }
                return Ok(ExitCode::FAILURE);
            }
            println!("Workspace valid");
        }
        Operation::Clean { design, apply, .. } => {
            let candidates = workspace.clean(design.as_deref(), apply)?;
            for path in candidates {
                if apply {
                    println!("Removed {}", path.display());
                } else {
                    println!("Would remove {}", path.display());
                }
            }
        }
        Operation::Archive { design } => {
            workspace.archive(&design)?;
            println!("Archived {} in place", design.display());
        }
        Operation::Export { zip } => {
            bundle::export(&workspace, &zip)?;
            println!("Exported {}", zip.display());
        }
        Operation::Deps {
            command:
                Deps::Set {
                    design,
                    mut targets,
                    mut inputs,
                    firmware,
                    clear_firmware,
                },
        } => {
            targets.sort();
            targets.dedup();
            inputs.sort();
            inputs.dedup();
            let firmware = if clear_firmware || !firmware.is_empty() {
                let mut pins = firmware_pins(firmware)?;
                pins.sort();
                pins.dedup();
                Some(pins)
            } else {
                None
            };
            workspace.set_dependencies(&design, targets, inputs, firmware)?;
            println!("Recorded checked dependencies for {}", design.display());
        }
        Operation::Output {
            command: Generated::Source { design },
        } => {
            println!("{}", workspace.render_source(&design)?);
        }
        Operation::Output {
            command:
                Generated::Publish {
                    design,
                    filename,
                    staged,
                    source,
                },
        } => {
            workspace.publish_output(&design, &filename, &staged, &source)?;
            println!("Published {}", filename.display());
        }
        Operation::Output {
            command: Generated::Retire { design, filename },
        } => {
            workspace.retire_output(&design, &filename)?;
            println!("Retired {}", filename.display());
        }
        Operation::Init { .. }
        | Operation::Restore { .. }
        | Operation::Skills { .. }
        | Operation::Prereq { .. } => {
            unreachable!()
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run(Cli::parse()).context("hardware workspace") {
        Ok(status) => status,
        Err(error) => {
            eprintln!("hw: {error:#}");
            ExitCode::FAILURE
        }
    }
}
