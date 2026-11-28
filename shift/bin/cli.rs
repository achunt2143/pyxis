//! Shift CLI - Command Line Interface for `org.pyxis.Shift` over Echo IPC.

use clap::{Parser, Subcommand};
use pyxis_echo::EchoClient;
use pyxis_shift::{echo_ipc::resolve_echo_socket_path, ProcessNode};
use serde_json::{json, Value};

const SHIFT_SERVICE: &str = "org.pyxis.Shift";

#[derive(Parser)]
#[command(name = "shift", about = "Pyxis Process Manager CLI", version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List all running processes
    #[command(name = "ps")]
    List {
        #[arg(short, long)]
        detailed: bool,
    },

    /// Launch a new process via systemd transient unit
    #[command(name = "launch")]
    Launch {
        #[arg(short, long)]
        app: String,
        #[arg(short, long)]
        exec: String,
        #[arg(short = 'a', long)]
        args: Vec<String>,
        #[arg(short, long, default_value = "256")]
        memory: u32,
    },

    /// Terminate a process
    #[command(name = "kill")]
    Kill {
        pid: u32,
        #[arg(short, long)]
        force: bool,
    },

    /// Get detailed process information
    #[command(name = "info")]
    Info { pid: u32 },

    /// Show process tree hierarchy
    #[command(name = "tree")]
    Tree,

    /// Suspend a running process
    #[command(name = "suspend")]
    Suspend { pid: u32 },

    /// Resume a suspended process
    #[command(name = "resume")]
    Resume { pid: u32 },

    /// Show resource usage for a process
    #[command(name = "resources")]
    Resources { pid: u32 },

    /// Show host system resource usage
    #[command(name = "sys")]
    Sys,

    /// Monitor all processes continuously
    #[command(name = "monitor")]
    Monitor {
        #[arg(short, long, default_value = "1000")]
        interval: u64,
    },
}

async fn call_shift(client: &EchoClient, method: &str, args: Value) -> anyhow::Result<Value> {
    client
        .call_method(SHIFT_SERVICE, SHIFT_SERVICE, method, args)
        .await
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();
    let cli = Cli::parse();
    let client = EchoClient::connect_to(&resolve_echo_socket_path()).await?;

    match cli.command {
        Commands::List { detailed } => {
            let val = call_shift(&client, "ListProcesses", json!({})).await?;
            let list = val
                .as_array()
                .or_else(|| val.get("processes").and_then(|v| v.as_array()))
                .cloned()
                .unwrap_or_default();
            println!("{:<6} {:<10} {:<26} {:<10} Unit", "PID", "OS_PID", "App ID", "State");
            for p in &list {
                println!(
                    "{:<6} {:<10} {:<26} {:<10} {}",
                    p["pid"].as_u64().unwrap_or(0),
                    p["os_pid"].as_u64().map(|n| n.to_string()).unwrap_or_else(|| "-".into()),
                    p["app_id"].as_str().unwrap_or(""),
                    p["state"].as_str().unwrap_or(""),
                    p["unit_name"].as_str().unwrap_or("-")
                );
                if detailed {
                    println!(
                        "  exec={} uptime={}s created={}",
                        p["executable"].as_str().unwrap_or(""),
                        p["uptime_seconds"].as_u64().unwrap_or(0),
                        p["created_at"].as_str().unwrap_or("")
                    );
                }
            }
        }
        Commands::Launch { app, exec, args, memory } => {
            let res = call_shift(
                &client,
                "LaunchProcess",
                json!({
                    "app_id": app,
                    "executable": exec,
                    "args": args,
                    "memory_limit_mb": memory,
                }),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Kill { pid, force } => {
            let res = if force {
                call_shift(&client, "KillProcess", json!({ "pid": pid, "signal": libc::SIGKILL })).await?
            } else {
                call_shift(&client, "TerminateProcess", json!({ "pid": pid })).await?
            };
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Info { pid } => {
            let res = call_shift(&client, "GetProcess", json!({ "pid": pid })).await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Tree => {
            let val = call_shift(&client, "GetProcessTree", json!({ "parent_pid": 0 })).await?;
            let nodes: Vec<ProcessNode> = serde_json::from_value(val["nodes"].clone()).unwrap_or_default();
            for root in nodes.iter().filter(|n| n.parent_pid.is_none()) {
                print_tree_node(root, &nodes, 0);
            }
        }
        Commands::Suspend { pid } => {
            let res = call_shift(&client, "SuspendProcess", json!({ "pid": pid })).await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Resume { pid } => {
            let res = call_shift(&client, "ResumeProcess", json!({ "pid": pid })).await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Resources { pid } => {
            let res = call_shift(&client, "GetResourceUsage", json!({ "pid": pid })).await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Sys => {
            let res = call_shift(&client, "GetSystemResources", json!({})).await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        Commands::Monitor { interval } => loop {
            print!("\x1B[2J\x1B[1;1H");
            let list = call_shift(&client, "ListProcesses", json!({})).await?;
            let sys = call_shift(&client, "GetSystemResources", json!({})).await?;
            println!("System: {}", sys);
            println!("Processes: {}", list);
            tokio::time::sleep(tokio::time::Duration::from_millis(interval)).await;
        },
    }

    Ok(())
}

fn print_tree_node(node: &ProcessNode, all: &[ProcessNode], depth: usize) {
    let indent = "  ".repeat(depth);
    println!("{}{} (PID {})", indent, node.app_id, node.pid);
    for child in &node.children {
        if let Some(c) = all.iter().find(|n| n.pid == *child) {
            print_tree_node(c, all, depth + 1);
        }
    }
}
