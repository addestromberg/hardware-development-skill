use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;
use std::process::Command;

const HW_SOURCE: &str = "https://github.com/addestromberg/hardware-development-skill/releases";

struct Software {
    name: &'static str,
    scope: &'static str,
    probes: &'static [(&'static str, &'static [&'static str])],
    tested_version: Option<&'static str>,
    source: &'static str,
    detail: &'static str,
}

const SOFTWARE: &[Software] = &[
    Software {
        name: "Codex",
        scope: "agent-assisted development",
        probes: &[("codex", &["--version"])],
        tested_version: None,
        source: "https://developers.openai.com/codex/cli/",
        detail: "Install the CLI and sign in on the devbox.",
    },
    Software {
        name: "SolidCraft",
        scope: "mechanical",
        probes: &[("solidcraft-cli", &["--version"])],
        tested_version: Some("0.55.0"),
        source: "https://github.com/tangency-labs/solidcraft/releases",
        detail: "Use the CLI for snapshots, drawings and mechanical work on a headless devbox.",
    },
    Software {
        name: "PCBCraft",
        scope: "electrical",
        probes: &[("pcbcraft-cli", &["--version"])],
        tested_version: Some("0.2.0"),
        source: "https://github.com/tangency-labs/pcbcraft/releases",
        detail: "Default for new PCB projects. Save the editable project as a folder for text diffs.",
    },
    Software {
        name: "KiCad",
        scope: "existing KiCad designs",
        probes: &[("kicad-cli", &["version"])],
        tested_version: Some("9.0.2"),
        source: "https://www.kicad.org/download/linux/",
        detail: "Use the native CLI for existing KiCad projects and interchange checks.",
    },
    Software {
        name: "Blender",
        scope: "product renders",
        probes: &[("blender", &["--version"])],
        tested_version: Some("4.3.2"),
        source: "https://www.blender.org/download/",
        detail: "Run an EEVEE background render to check the devbox graphics stack.",
    },
    Software {
        name: "Git",
        scope: "workspace and firmware",
        probes: &[("git", &["--version"])],
        tested_version: None,
        source: "https://git-scm.com/downloads",
        detail: "Used by default for new workspaces and for firmware repositories, submodules and commit pins.",
    },
    Software {
        name: "FieldCraft",
        scope: "structural, thermal and CFD simulation",
        probes: &[("fieldcraft-cli", &["--version"])],
        tested_version: Some("0.9.1"),
        source: "https://github.com/tangency-labs/fieldcraft/releases",
        detail: "Preferred for supported simulation cases. Keep the replayable JSON commands and case inputs.",
    },
    Software {
        name: "ngspice",
        scope: "SPICE simulation",
        probes: &[("ngspice", &["--version"])],
        tested_version: None,
        source: "https://ngspice.sourceforge.io/download.html",
        detail: "Install when the project needs standalone circuit simulation.",
    },
    Software {
        name: "OpenFOAM",
        scope: "CFD simulation",
        probes: &[
            ("foamVersion", &[]),
            ("foamRun", &["-help"]),
            ("simpleFoam", &["-help"]),
        ],
        tested_version: None,
        source: "https://openfoam.org/download/",
        detail: "Use when the project needs an OpenFOAM solver. Load its environment before checking PATH.",
    },
    Software {
        name: "CalculiX",
        scope: "FEM simulation",
        probes: &[("ccx", &["-v"])],
        tested_version: None,
        source: "https://www.dhondt.de/",
        detail: "Use when the project specifies CalculiX for finite-element analysis.",
    },
];

#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SoftwareStatus {
    Available,
    OlderThanTested,
    Missing,
    VersionUnknown,
    ProbeFailed,
}

impl SoftwareStatus {
    fn label(&self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::OlderThanTested => "older than tested",
            Self::Missing => "missing",
            Self::VersionUnknown => "version unknown",
            Self::ProbeFailed => "probe failed",
        }
    }
}

#[derive(Serialize)]
struct Tool {
    name: &'static str,
    scope: &'static str,
    command: &'static str,
    version: Option<String>,
    tested_version: Option<&'static str>,
    status: SoftwareStatus,
    source: &'static str,
    detail: &'static str,
}

struct Mcp {
    name: &'static str,
    aliases: &'static [&'static str],
    source: &'static str,
    detail: &'static str,
}

const MCP: &[Mcp] = &[
    Mcp {
        name: "SolidCraft MCP",
        aliases: &["solidcraft", "solidcraft-mcp"],
        source: "https://docs.solidcraft.io/guide/mcp.html",
        detail: "Vendor server bundled with SolidCraft. Headless registration: codex mcp add solidcraft -- solidcraft-cli mcp --headless",
    },
    Mcp {
        name: "PCBCraft MCP",
        aliases: &["pcbcraft", "pcbcraft-mcp"],
        source: "https://github.com/tangency-labs/pcbcraft/blob/v0.2.0/docs/mcp.md",
        detail: "Vendor server bundled with PCBCraft. Headless registration: codex mcp add pcbcraft -- pcbcraft-cli mcp",
    },
    Mcp {
        name: "KiCad MCP",
        aliases: &["kicad", "kicad-mcp", "kicad-mcp-server"],
        source: "https://github.com/Seeed-Studio/kicad-mcp-server",
        detail: "Optional Seeed Studio server. See its KiCad version and Python requirements.",
    },
    Mcp {
        name: "Blender MCP",
        aliases: &["blender", "blender-mcp", "dcc-mcp-blender"],
        source: "https://github.com/dcc-mcp/dcc-mcp-blender",
        detail: "Optional community server. Follow the headless bootstrap instructions if using a devbox.",
    },
    Mcp {
        name: "FieldCraft MCP",
        aliases: &["fieldcraft", "fieldcraft-mcp"],
        source: "https://github.com/tangency-labs/fieldcraft/blob/v0.9.1/docs/mcp.md",
        detail: "Vendor server bundled with FieldCraft. Headless registration: codex mcp add fieldcraft -- fieldcraft-cli mcp --headless",
    },
    Mcp {
        name: "ngspice MCP",
        aliases: &["ngspice", "ngspice-mcp"],
        source: "https://github.com/gtnoble/ngspice-mcp",
        detail: "Optional community server for SPICE. Record the chosen solver and server for other simulations in agent/toolchain.md.",
    },
    Mcp {
        name: "Git MCP",
        aliases: &["git", "git-mcp", "mcp-server-git"],
        source: "https://github.com/modelcontextprotocol/servers/tree/main/src/git",
        detail: "Optional reference server for firmware repositories. The Git CLI handles hw's commit checks.",
    },
];

#[derive(Deserialize)]
struct CodexServer {
    name: String,
    #[serde(default = "enabled_by_default")]
    enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum McpStatus {
    Configured,
    Disabled,
    NotConfigured,
    Unknown,
}

impl McpStatus {
    fn label(&self) -> &'static str {
        match self {
            Self::Configured => "configured",
            Self::Disabled => "disabled",
            Self::NotConfigured => "not configured",
            Self::Unknown => "configuration unknown",
        }
    }
}

#[derive(Serialize)]
struct Server {
    name: &'static str,
    config_names: &'static [&'static str],
    status: McpStatus,
    source: &'static str,
    detail: &'static str,
}

#[derive(Serialize)]
pub struct Inventory {
    os: &'static str,
    architecture: &'static str,
    tools: Vec<Tool>,
    mcp: Vec<Server>,
    project_notes: Option<&'static str>,
}

fn version_parts(token: &str) -> Option<([u32; 3], bool)> {
    let (core, suffix) = token.split_once('-').unwrap_or((token, ""));
    let numbers: Vec<u32> = core
        .split('.')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    if numbers.is_empty() || numbers.len() > 3 {
        return None;
    }
    let mut parts = [0; 3];
    parts[..numbers.len()].copy_from_slice(&numbers);
    let suffix = suffix.to_ascii_lowercase();
    let stable = !["alpha", "beta", "rc", "pre", "dev"]
        .iter()
        .any(|prefix| suffix.starts_with(prefix));
    Some((parts, stable))
}

fn version_from_banner(banner: &str) -> Option<&str> {
    let bare = banner.trim();
    if version_parts(bare).is_some() {
        return Some(bare);
    }
    let mut fallback = None;
    for raw in banner.split_whitespace() {
        let token = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
        let Some(start) = token.find(|c: char| c.is_ascii_digit()) else {
            continue;
        };
        let prefix = &token[..start];
        if !matches!(prefix, "" | "v" | "V") && !prefix.ends_with('-') {
            continue;
        }
        let version = token[start..].split('+').next()?.trim_end_matches('.');
        if version_parts(version).is_none() {
            continue;
        }
        if version.contains('.') {
            return Some(version);
        }
        if !prefix.is_empty() {
            fallback.get_or_insert(version);
        }
    }
    fallback
}

fn probe(root: &Path, config: &Software) -> Tool {
    let mut command = config.probes[0].0;
    let mut version = None;
    let mut status = SoftwareStatus::Missing;
    for (binary, args) in config.probes {
        match Command::new(binary).args(*args).current_dir(root).output() {
            Ok(output) if output.status.success() => {
                command = binary;
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                version = version_from_banner(&stdout)
                    .or_else(|| version_from_banner(&stderr))
                    .map(str::to_owned);
                status = if let Some((observed, expected)) = version
                    .as_deref()
                    .and_then(version_parts)
                    .zip(config.tested_version.and_then(version_parts))
                {
                    if observed < expected {
                        SoftwareStatus::OlderThanTested
                    } else {
                        SoftwareStatus::Available
                    }
                } else if version.is_some() {
                    SoftwareStatus::Available
                } else {
                    SoftwareStatus::VersionUnknown
                };
                if version.is_some() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ if status == SoftwareStatus::Missing => {
                command = binary;
                status = SoftwareStatus::ProbeFailed;
            }
            _ => {}
        }
    }
    Tool {
        name: config.name,
        scope: config.scope,
        command,
        version,
        tested_version: config.tested_version,
        status,
        source: config.source,
        detail: config.detail,
    }
}

fn configured_mcp(root: &Path) -> Option<Vec<CodexServer>> {
    let output = Command::new("codex")
        .args(["mcp", "list", "--json"])
        .current_dir(root)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    // Read names and enabled flags. Command lines, environment and URLs may contain credentials.
    serde_json::from_slice(&output.stdout).ok()
}

fn mcp_status(servers: Option<&[CodexServer]>, config: &Mcp) -> McpStatus {
    let Some(servers) = servers else {
        return McpStatus::Unknown;
    };
    let mut matching = servers
        .iter()
        .filter(|s| {
            config
                .aliases
                .iter()
                .any(|name| s.name.eq_ignore_ascii_case(name))
        })
        .peekable();
    if matching.peek().is_none() {
        McpStatus::NotConfigured
    } else if matching.any(|s| s.enabled) {
        McpStatus::Configured
    } else {
        McpStatus::Disabled
    }
}

pub fn collect(root: &Path) -> Inventory {
    let mut tools = vec![Tool {
        name: "hw",
        scope: "workspace",
        command: "hw",
        version: Some(env!("CARGO_PKG_VERSION").into()),
        tested_version: None,
        status: SoftwareStatus::Available,
        source: HW_SOURCE,
        detail: "Use the matching release when restoring a project.",
    }];
    tools.extend(SOFTWARE.iter().map(|tool| probe(root, tool)));
    let configured = configured_mcp(root);
    let mcp = MCP
        .iter()
        .map(|config| Server {
            name: config.name,
            config_names: config.aliases,
            status: mcp_status(configured.as_deref(), config),
            source: config.source,
            detail: config.detail,
        })
        .collect();
    let notes = "agent/toolchain.md";
    Inventory {
        os: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        tools,
        mcp,
        project_notes: root.join(notes).is_file().then_some(notes),
    }
}

impl Inventory {
    pub fn print(&self) {
        println!("Devbox prerequisites ({} {})", self.os, self.architecture);
        for tool in &self.tools {
            let version = tool.version.as_deref().unwrap_or("version unavailable");
            println!(
                "\n{} [{}]: {} ({})",
                tool.name,
                tool.scope,
                tool.status.label(),
                version
            );
            if let Some(tested) = tool.tested_version {
                println!("  Tested baseline: {tested}");
            }
            println!(
                "  Command: {}\n  {}\n  Source: {}",
                tool.command, tool.detail, tool.source
            );
        }
        println!("\nOptional MCP servers (Codex configuration)");
        for server in &self.mcp {
            println!(
                "  {}: {}\n    {}\n    Source: {}",
                server.name,
                server.status.label(),
                server.detail,
                server.source
            );
        }
        if let Some(notes) = self.project_notes {
            println!("\nAdditional project requirements: {notes}");
        }
    }
}
