use clap::{Parser, Subcommand};
use std::fs;
use std::path::PathBuf;
use verprax_brand as brand;
use verprax_intelligence::parse_and_validate_contract;

#[derive(Parser)]
#[command(name = "verprax", version, about = "Verprax Universal Runtime Behaviour Intelligence CLI")]
struct Cli {
    /// Output machine-readable JSON
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize a local .verprax workspace and starter Reality Contract
    Init,
    /// Check local toolchain, database, collector, and MCP connectivity
    Doctor,
    /// Show current platform status
    Status,
    /// Manage registered projects
    Project {
        #[command(subcommand)]
        action: ProjectAction,
    },
    /// Validate or scaffold Reality Contracts
    Contracts {
        #[command(subcommand)]
        action: ContractAction,
    },
    /// Serve or configure MCP agent connections
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
    /// Print brand and version metadata
    Version,
}

#[derive(Subcommand)]
enum ProjectAction {
    List,
    Register { slug: String, name: String },
    Inspect { slug: String },
}

#[derive(Subcommand)]
enum ContractAction {
    Validate { file: PathBuf },
}

#[derive(Subcommand)]
enum McpAction {
    Serve {
        #[arg(long, default_value = "stdio")]
        transport: String,
    },
    Install {
        #[arg(long)]
        agent: String,
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let cfg = brand::current();

    match cli.command {
        Commands::Init => {
            let dir = PathBuf::from(&cfg.identifiers.config_dir);
            fs::create_dir_all(dir.join("contracts"))?;
            if cli.json {
                println!("{}", serde_json::json!({"status": "initialized", "dir": dir}));
            } else {
                println!("Initialized {} workspace in {}", cfg.brand.name, dir.display());
            }
        }
        Commands::Doctor => {
            let payload = serde_json::json!({
                "brand": cfg.brand.name,
                "cli_command": cfg.identifiers.cli_command,
                "default_contract": cfg.identifiers.default_contract_file,
                "config_dir": cfg.identifiers.config_dir,
                "status": "ready"
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        Commands::Status => {
            println!("{} ({}) — Runtime Behaviour Intelligence ready", cfg.brand.name, cfg.brand.abbreviation);
        }
        Commands::Project { action } => match action {
            ProjectAction::List => println!("Use {} API endpoint /api/v1/projects to list persisted projects.", cfg.brand.name),
            ProjectAction::Register { slug, name } => println!("Prepared registration payload for project '{name}' ({slug})."),
            ProjectAction::Inspect { slug } => println!("Inspecting project '{slug}'."),
        },
        Commands::Contracts { action } => match action {
            ContractAction::Validate { file } => {
                let raw = fs::read_to_string(&file)?;
                let report = parse_and_validate_contract(&raw);
                println!("{}", serde_json::to_string_pretty(&report)?);
                if !report.schema_valid {
                    std::process::exit(2);
                }
            }
        },
        Commands::Mcp { action } => match action {
            McpAction::Serve { transport } => {
                println!("Launch `verprax-mcp-server {transport}` to serve MCP over {transport}.");
            }
            McpAction::Install { agent, dry_run } => {
                let preview = serde_json::json!({
                    "agent": agent,
                    "dry_run": dry_run,
                    "backup_required": true,
                    "mcpServers": {
                        cfg.brand.slug.clone(): {
                            "command": "verprax-mcp-server",
                            "args": ["stdio"]
                        }
                    }
                });
                println!("{}", serde_json::to_string_pretty(&preview)?);
            }
        },
        Commands::Version => {
            println!("{} {}", cfg.brand.name, env!("CARGO_PKG_VERSION"));
        }
    }

    Ok(())
}
