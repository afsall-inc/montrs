// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

pub mod command;
pub mod config;
pub mod error;
pub mod ext;
pub mod mcp;
pub mod utils;

use clap::{Parser, Subcommand};
use montrs_core::AgentError;

#[derive(Parser, Debug)]
#[command(name = "cargo")]
#[command(bin_name = "cargo")]
pub enum CargoCli {
    Montrs(MontrsCli),
}

#[derive(Parser, Debug)]
#[command(name = "montrs")]
#[command(about = "MontRS Meta-framework CLI", long_about = None)]
pub struct MontrsCli {
    #[command(subcommand)]
    pub command: Commands,

    /// Build artifacts in release mode, with optimizations.
    #[arg(short, long)]
    pub release: bool,

    /// Turn on partial hot-reloading.
    #[arg(long)]
    pub hot_reload: bool,

    /// The features to use when compiling all targets.
    #[arg(long)]
    pub features: Vec<String>,

    /// Verbosity (none: info, errors & warnings, -v: verbose, -vv: very verbose).
    #[arg(short, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Output logs from dependencies (multiple --log accepted).
    #[arg(long)]
    pub log: Vec<String>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Build the project for production.
    Build {
        /// Build in development mode (dev overlay, debug assertions) instead of
        /// production. Overrides `[deploy] mode`.
        #[arg(long)]
        dev: bool,

        /// Deploy target(s) to build: `ssr`, `static`, `desktop`, `mobile`,
        /// a comma-separated list, or `all`. Overrides `MONTRS_TARGET` and
        /// `[deploy] target`.
        #[arg(long, value_name = "TARGETS")]
        target: Option<String>,
    },
    /// Remove build artifacts and reclaim disk space.
    Clean {
        /// Also remove nested targets in `apps/`, `templates/`, `examples/`,
        /// and standalone codegen crates (the workspace target alone is often
        /// only a fraction of the total).
        #[arg(long)]
        all: bool,

        /// Report what would be removed without deleting anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Serve the project for development with hot-reload.
    Serve {
        /// Also watch the workspace `packages/` tree (framework contributor mode).
        #[arg(long)]
        watch_workspace: bool,
    },
    /// Watch for changes and rebuild automatically.
    Watch {
        /// Also watch the workspace `packages/` tree (framework contributor mode).
        #[arg(long)]
        watch_workspace: bool,
    },
    /// Run cargo tests for app, client and server.
    Test {
        /// If specified, filters tests by name.
        filter: Option<String>,

        /// Report format (human, json, junit).
        #[arg(long, default_value = "human")]
        report: String,

        /// Output file for the report (if not human).
        #[arg(long)]
        output: Option<String>,

        /// Run tests in parallel jobs.
        #[arg(short = 'j', long)]
        jobs: Option<usize>,

        /// Scaffold a standard `tests/app.rs` suite using `montrs::suite!`.
        #[arg(long)]
        init: bool,
    },
    /// Run performance benchmarks.
    Bench {
        /// The target file to benchmark (optional).
        #[arg(index = 1)]
        target: Option<String>,

        /// Number of measurement iterations.
        #[arg(long, default_value = "100")]
        iterations: u32,

        /// Number of warm-up iterations.
        #[arg(long, default_value = "10")]
        warmup: u32,

        /// Benchmark timeout in seconds.
        #[arg(long)]
        timeout: Option<u64>,

        /// Filter benchmarks by name.
        #[arg(short, long)]
        filter: Option<String>,

        /// Export report to JSON file.
        #[arg(long)]
        json_output: Option<String>,

        /// Simple/Native mode: Benchmarks a file/binary directly without project overhead.
        #[arg(long)]
        simple: bool,

        /// Generate weight file from benchmark results (Substrate-style).
        #[arg(long)]
        generate_weights: Option<String>,
    },
    /// Format the project's Rust and view! code.
    Fmt {
        /// Check if files are formatted without modifying them.
        #[arg(long)]
        check: bool,
        /// Path to format (default: current directory).
        #[arg(default_value = ".")]
        path: String,
        /// Verbose output.
        #[arg(short, long)]
        verbose: bool,
    },
    /// Start the server and end-2-end tests.
    #[command(name = "e2e")]
    E2e {
        /// Run browsers in headless mode.
        #[arg(long)]
        headless: bool,

        /// Keep the server running after tests complete.
        #[arg(long)]
        keep_alive: bool,

        /// Specify browser to use (chromium, firefox, webkit).
        #[arg(long)]
        browser: Option<String>,
    },
    /// Create a new project from a template.
    New {
        /// Name of the project.
        name: String,
        /// Template to use (default, monorepo, todo, api, desktop, saas).
        #[arg(short, long, default_value = "default")]
        template: String,
        /// Initialize with MontRS UI theming system.
        #[arg(long)]
        ui: bool,
        /// List available templates.
        #[arg(long)]
        list_templates: bool,
    },
    /// Run custom tasks defined in montrs.toml.
    Run {
        /// Name of the task to run.
        task: String,
        /// Only run tasks whose declared sources changed (or are new).
        #[arg(long)]
        affected: bool,
        /// Git revision to compare against for `--affected` (default: uncommitted only).
        #[arg(long)]
        since: Option<String>,
        /// Disable the task run cache for this invocation.
        #[arg(long)]
        no_cache: bool,
    },
    /// List available tasks.
    Tasks,
    /// Generate shell completions.
    Completions {
        /// Shell to generate completions for.
        shell: clap_complete::Shell,
    },
    /// Upgrade the MontRS CLI to the latest version.
    Upgrade,
    /// Generate an agent-readable specification and snapshot of the project.
    Spec {
        /// Include documentation in the snapshot.
        #[arg(long)]
        include_docs: bool,
        /// Output format (json, yaml, txt).
        #[arg(long, default_value = "json")]
        format: String,
    },
    /// Generate a single-file "sketch" of a MontRS component.
    Sketch {
        /// Name of the sketch file.
        name: String,
        /// Component type (plate, route, or app).
        #[arg(short, long, default_value = "plate")]
        kind: String,
    },
    /// Expand a sketch file into a full MontRS workspace structure.
    Expand {
        /// Path to the sketch file.
        path: String,
    },
    /// Generate boilerplate for plates and routes.
    Generate {
        #[command(subcommand)]
        subcommand: GenerateSubcommand,
    },
    /// Agent-facing tools for validation, diagnostics, and atomic changes.
    Agent {
        #[command(subcommand)]
        subcommand: AgentSubcommand,
    },
    /// Model Context Protocol (MCP) server mode.
    Mcp {
        #[command(subcommand)]
        subcommand: McpSubcommand,
    },
    /// List or search the CLI command packs.
    #[command(name = "commands")]
    CommandPacks {
        /// Case-insensitive prefix search across command names and keywords.
        query: Option<String>,
        /// Restrict to one pack (core, agent, authoring, quality, tooling).
        #[arg(long)]
        pack: Option<String>,
        /// Output matching commands as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Initialize the MontRS UI theming system.
    #[command(name = "ui")]
    Ui {
        #[command(subcommand)]
        subcommand: UiSubcommand,
    },
    /// Add components, icons, themes, or libraries to a MontRS app
    /// (shadcn-style registry). Run `montrs add --list` to see everything.
    Add {
        /// Items to add (e.g. `button`, `card`, `badge`). Components resolve
        /// against the montrs-ui registry.
        #[arg(value_name = "ITEMS")]
        items: Vec<String>,
        /// Add a library (crate) dependency, e.g. `montrs add --library montrs-content`.
        #[arg(long, value_name = "CRATE")]
        library: Option<String>,
        /// Add the montrs-icons library dependency.
        #[arg(long)]
        icons: bool,
        /// Add a UI theme preset to style/main.css, e.g. `montrs add --theme dark`.
        #[arg(long, value_name = "THEME")]
        theme: Option<String>,
        /// Add a single icon as a standalone component,
        /// e.g. `montrs add --icon lucide/home` or `montrs add --icon tabler/arrow-right`.
        #[arg(long, value_name = "COLLECTION/NAME")]
        icon: Option<String>,
        /// List everything available to add.
        #[arg(long)]
        list: bool,
        /// Directory of the MontRS app (defaults to the current directory).
        #[arg(short, long, default_value = ".")]
        path: String,
    },
    /// Manage environment variables (montrs.toml [env]).
    Env {
        #[command(subcommand)]
        subcommand: EnvSubcommand,
    },
    /// Generate a lockfile for tool versions.
    Lock,
    /// Install all prerequisites and dependencies for MontRS serve/build.
    #[command(visible_alias = "i")]
    Install {
        /// Install a specific tool by registry name (e.g. "tailwindcss" or "tailwindcss@4").
        #[arg(long)]
        tool: Option<String>,
        /// Reinstall even if already installed.
        #[arg(long)]
        force: bool,
        /// Show what would be installed without making changes.
        #[arg(long)]
        dry_run: bool,
    },
    /// Generate shell activation script (eval this in your shell rc).
    Activate {
        /// Shell type (bash, zsh, fish, pwsh). Defaults to auto-detect.
        #[arg(short, long, default_value = "auto")]
        shell: String,
    },
    /// Generate shell deactivation script.
    Deactivate {
        /// Shell type (bash, zsh, fish, pwsh). Defaults to auto-detect.
        #[arg(short, long, default_value = "auto")]
        shell: String,
    },
    /// Rebuild all tool shims.
    Reshim,
    /// Verify deterministic test fabric and baseline invariants.
    Verify {
        /// Update existing baselines to current measured values.
        #[arg(long)]
        update: bool,
        /// Show detailed diagnostic report.
        #[arg(long)]
        report: bool,
        /// Check only UI & layout.
        #[arg(long)]
        ui: bool,
        /// Check only API & route schemas.
        #[arg(long)]
        api: bool,
        /// Run determinism self-consistency checks.
        #[arg(long)]
        self_check: bool,
    },
    /// Manage services (daemons) defined in montrs.toml.
    Services {
        #[command(subcommand)]
        subcommand: ServicesSubcommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum ServicesSubcommand {
    /// List all services and their status.
    List,
    /// Start a service (or all with --all).
    Start {
        /// Service name (or "all").
        name: Option<String>,
        /// Start all services.
        #[arg(long)]
        all: bool,
    },
    /// Stop a service (or all with --all).
    Stop {
        /// Service name (or "all").
        name: Option<String>,
        /// Stop all services.
        #[arg(long)]
        all: bool,
    },
    /// Restart a service.
    Restart {
        /// Service name.
        name: String,
    },
    /// Show the status of a service (or all if no name).
    Status {
        /// Service name (optional).
        name: Option<String>,
    },
    /// View service logs.
    Logs {
        /// Service name (optional — shows all if not specified).
        name: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum AgentSubcommand {
    /// Validate structural correctness and project invariants.
    Check {
        /// Path to check.
        #[arg(default_value = ".")]
        path: String,
        /// Output in JSON format.
        #[arg(long)]
        json: bool,
    },
    /// Assess project health and agent-readability.
    Doctor {
        /// Optional package to focus on.
        #[arg(short, long)]
        package: Option<String>,
        /// Output in JSON format.
        #[arg(long)]
        json: bool,
    },
    /// Show a diagnostic diff for an error file, including the offending code and the suggested fix.
    Diff {
        /// Path to the error file or diagnostic report.
        path: String,
    },
    /// List all active and resolved errors tracked by the agent.
    ListErrors {
        /// Filter by status (active or resolved).
        #[arg(short, long)]
        status: Option<String>,
        /// Output in JSON format.
        #[arg(long)]
        json: bool,
    },
    /// Resolve a specific tracked error by ID.
    Resolve {
        /// The error ID to resolve.
        id: String,
        /// A message describing the fix.
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Regenerate the agent snapshot (agent.json).
    Snapshot {
        /// Output format (json, yaml, txt).
        #[arg(long, default_value = "json")]
        format: String,
    },
    /// Audit the size of all agent-facing text sources.
    Context {
        /// Output the full inventory as JSON.
        #[arg(long)]
        json: bool,
        /// Run executable-rule probes and report context coverage.
        #[arg(long)]
        eval: bool,
        /// Fail when total agent-facing text exceeds this approximate token count.
        #[arg(long)]
        max_tokens: Option<usize>,
        /// Fail when unverified agent-facing text exceeds this approximate token count.
        #[arg(long)]
        max_unverified_tokens: Option<usize>,
    },
    /// List, inspect, and run typed executable skills.
    Skills {
        /// Show details for a specific skill by name.
        #[arg(short, long)]
        name: Option<String>,
        /// Execute the skill's command and check steps.
        #[arg(long)]
        run: bool,
        /// Answer for an ask step, as KEY=VALUE. Repeatable.
        #[arg(long = "input", value_name = "KEY=VALUE")]
        inputs: Vec<String>,
    },
    /// Manage PR documentation (prdoc.md).
    Prdoc {
        #[command(subcommand)]
        subcommand: PrdocSubcommand,
    },
    /// Manage agent rules and IDE integration.
    Rules {
        #[command(subcommand)]
        subcommand: RulesSubcommand,
    },
    /// Generate changelogs and manage version bumps from prdocs.
    Changelog {
        #[command(subcommand)]
        subcommand: ChangelogSubcommand,
    },
    /// Manage agent ignore patterns (.agentignore).
    Ignore {
        #[command(subcommand)]
        subcommand: IgnoreSubcommand,
    },
    /// Check package dependency graph for layer violations.
    Deps {
        /// Output in JSON format.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum RulesSubcommand {
    /// Scaffold agent rules into .agent/rules/ and export IDE configurations.
    Setup,
    /// Export rules to a specific IDE format.
    Export {
        /// Target IDE format (trae, cursor, opencode).
        format: String,
    },
    /// List available rule sets in .agent/rules/.
    List,
}

#[derive(Subcommand, Debug)]
pub enum IgnoreSubcommand {
    /// Create a .agentignore file from .gitignore and defaults.
    Setup,
    /// Check if a path is ignored by .agentignore.
    Check {
        /// Path to check.
        path: String,
    },
    /// Export .agentignore to IDE-specific ignore files.
    Export {
        /// Target IDE format (opencode, cursor, trae).
        format: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum PrdocSubcommand {
    /// Display a prdoc file as JSON.
    Show {
        /// Path to prdoc file.
        #[arg(default_value = "prdoc/pr_1.prdoc")]
        path: String,
    },
    /// Validate a prdoc file and report issues.
    Validate {
        /// Path to prdoc file.
        #[arg(default_value = "prdoc/pr_1.prdoc")]
        path: String,
        /// Branch name for backport validation (e.g., stable, release).
        #[arg(long)]
        branch: Option<String>,
    },
    /// Auto-generate a prdoc skeleton from PR context.
    Generate {
        /// PR number to generate from (uses gh CLI).
        #[arg(short, long)]
        pr: Option<u64>,
        /// Default bump level for all crates.
        #[arg(short, long, default_value = "minor")]
        bump: String,
        /// Target audience (app_dev, framework_dev, agent_user, operator).
        #[arg(short, long, default_value = "app_dev")]
        audience: String,
        /// Overwrite existing prdoc.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ChangelogSubcommand {
    /// Generate a CHANGELOG.md from merged prdocs.
    Generate {
        /// Git range to collect prdocs from (e.g., v0.1.0..HEAD).
        #[arg(short, long)]
        from: Option<String>,
        /// Git range end tag (used with --from).
        #[arg(short, long)]
        to: Option<String>,
        /// Output file path.
        #[arg(short, long, default_value = "CHANGELOG.md")]
        output: String,
    },
    /// Compute next version bumps based on prdocs since last release.
    Bump {
        /// Current version (defaults to workspace version).
        #[arg(short, long)]
        current: Option<String>,
        /// Git range for prdocs.
        #[arg(long)]
        from: Option<String>,
        /// Show what would change without writing files.
        #[arg(long)]
        dry_run: bool,
    },
    /// Verify all merged PRs since last release have prdocs.
    Verify {
        /// Git range to check.
        #[arg(long)]
        from: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum McpSubcommand {
    /// Start the MCP server over stdio.
    Serve,
}

#[derive(Subcommand, Debug)]
pub enum UiSubcommand {
    /// Initialize the MontRS UI theming system (creates components.json, CSS variables, tailwind.toml).
    Init {
        /// Base color theme (neutral, stone, zinc, mauve, olive, mist, taupe).
        #[arg(short, long, default_value = "neutral")]
        base_color: String,
        /// Accent color theme (blue, green, red, amber, etc.).
        #[arg(short, long)]
        accent_color: Option<String>,
        /// Base border radius (e.g. "0.5rem").
        #[arg(short, long, default_value = "0.5rem")]
        radius: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum EnvSubcommand {
    /// List all environment variables from montrs.toml [env].
    List,
    /// Set an environment variable (writes to montrs.toml).
    Set {
        /// Key=value pair (e.g. FOO=bar).
        key_value: String,
    },
    /// Unset an environment variable (removes from montrs.toml).
    Unset {
        /// Key to remove.
        key: String,
    },
    /// Execute a command with the resolved environment.
    Exec {
        /// Command to run.
        args: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum GenerateSubcommand {
    /// Generate a new plate.
    Plate {
        /// Name of the plate.
        name: String,
    },
    /// Generate a new route.
    Haptics {
        /// Name of the haptics provider.
        #[arg(short, long, default_value = "haptics")]
        name: String,
        /// Target platform (web, desktop, mobile).
        #[arg(short, long, default_value = "desktop")]
        target: String,
    },
    /// Generate a new route.
    Route {
        /// Path pattern for the route (e.g., "/users/:id").
        path: String,
        /// The plate to add this route to.
        #[arg(short, long)]
        plate: String,
    },
}

pub async fn run(cli: MontrsCli) -> anyhow::Result<()> {
    // Setup logger based on verbosity
    let log_level = match cli.verbose {
        0 => tracing::Level::INFO,
        1 => tracing::Level::DEBUG,
        _ => tracing::Level::TRACE,
    };

    // Initialize tracing if not already initialized
    let _ = tracing_subscriber::fmt()
        .with_max_level(log_level)
        .try_init();

    let mut config = config::MontrsConfig::load()?;
    config.verbose = cli.verbose;
    config.log = cli.log.clone();
    config.release = cli.release;
    // Propagate the --release flag to subcommands (they load their own config).
    unsafe {
        std::env::set_var(
            "MONTRS_RELEASE",
            if cli.release { "1" } else { "0" },
        );
    }
    config.hot_reload = cli.hot_reload;
    config.features = cli.features.clone();

    match cli.command {
        Commands::Build { dev, target } => {
            command::build::run(dev, target).await
        }
        Commands::Clean { all, dry_run } => command::clean::run(all, dry_run),
        Commands::Serve { watch_workspace } => {
            command::serve::run(watch_workspace).await
        }
        Commands::Watch { watch_workspace } => {
            command::watch::run(watch_workspace).await
        }
        Commands::Test {
            filter,
            report,
            output,
            jobs,
            init,
        } => command::test::run(filter, report, output, jobs, init).await,
        Commands::Bench {
            target,
            iterations,
            warmup,
            timeout,
            filter,
            json_output,
            simple,
            generate_weights,
        } => {
            command::bench::run(
                target,
                iterations,
                warmup,
                timeout,
                filter,
                json_output,
                simple,
                generate_weights,
            )
            .await
        }
        Commands::Fmt {
            check,
            path,
            verbose,
        } => command::fmt::run(config.fmt, check, path, verbose).await,
        Commands::E2e {
            headless,
            keep_alive,
            browser,
        } => command::e2e::run(headless, keep_alive, browser).await,
        Commands::New {
            name,
            template,
            ui,
            list_templates,
        } => {
            if list_templates {
                command::new::list().await?;
                return Ok(());
            }
            command::new::run(name, template).await?;
            if ui {
                command::ui_init::run(None, None, None).await?;
            }
            Ok(())
        }
        Commands::Run {
            task,
            affected,
            since,
            no_cache,
        } => command::run::run(task, affected, since, no_cache).await,
        Commands::Tasks => command::run::list().await,
        Commands::Completions { shell } => {
            use clap::CommandFactory;
            let mut cmd = MontrsCli::command();
            let name = cmd.get_name().to_string();
            clap_complete::generate(
                shell,
                &mut cmd,
                name,
                &mut std::io::stdout(),
            );
            Ok(())
        }
        Commands::Spec {
            include_docs,
            format,
        } => command::spec::run(include_docs, format).await,
        Commands::Sketch { name, kind } => {
            command::sketch::run(name, kind).await
        }
        Commands::Expand { path } => command::expand::run(path).await,
        Commands::Upgrade => command::upgrade::run().await,
        Commands::Generate { subcommand } => match subcommand {
            GenerateSubcommand::Plate { name } => {
                command::generate::plate(name).await
            }
            GenerateSubcommand::Haptics { name, target } => {
                command::generate::haptics(name, target).await
            }
            GenerateSubcommand::Route { path, plate } => {
                command::generate::route(path, plate).await
            }
        },
        Commands::Agent { subcommand } => {
            match command::agent::run(subcommand).await {
                Ok(output) => {
                    println!("{}", output);
                    Ok(())
                }
                Err(e) => {
                    eprintln!("Error running agent command: {}", e);
                    Err(e)
                }
            }
        }
        Commands::Mcp { subcommand } => command::mcp::run(subcommand).await,
        Commands::CommandPacks { query, pack, json } => {
            let output = command::packs::run(query, pack, json)?;
            print!("{output}");
            Ok(())
        }
        Commands::Ui { subcommand } => match subcommand {
            UiSubcommand::Init {
                base_color,
                accent_color,
                radius,
            } => {
                command::ui_init::run(
                    Some(base_color),
                    accent_color,
                    Some(radius),
                )
                .await
            }
        },
        Commands::Add {
            items,
            library,
            icons,
            theme,
            icon,
            list,
            path,
        } => {
            command::add::run(items, library, icons, theme, icon, list, &path)
                .await
        }
        Commands::Env { subcommand } => match subcommand {
            EnvSubcommand::List => command::env::list().await,
            EnvSubcommand::Set { key_value } => {
                command::env::set(&key_value).await
            }
            EnvSubcommand::Unset { key } => command::env::unset(&key).await,
            EnvSubcommand::Exec { args } => command::env::exec(&args).await,
        },
        Commands::Lock => command::lock::run().await,
        Commands::Install {
            tool,
            force,
            dry_run,
        } => command::install::run(tool, force, dry_run).await,
        Commands::Activate { shell } => command::shell::activate(&shell).await,
        Commands::Deactivate { shell } => {
            command::shell::deactivate(&shell).await
        }
        Commands::Reshim => command::shell::reshim().await,
        Commands::Verify {
            update,
            report,
            ui,
            api,
            self_check,
        } => {
            command::verify::run(command::verify::VerifyOptions {
                update,
                report,
                ui,
                api,
                self_check,
            })
            .await
        }
        Commands::Services { subcommand } => match subcommand {
            ServicesSubcommand::List => command::services::list().await,
            ServicesSubcommand::Start { name, all } => {
                if all || name.as_deref() == Some("all") {
                    command::services::start_all().await
                } else if let Some(name) = name {
                    command::services::start(&name).await
                } else {
                    anyhow::bail!("Specify a service name or --all");
                }
            }
            ServicesSubcommand::Stop { name, all } => {
                if all || name.as_deref() == Some("all") {
                    command::services::stop_all().await
                } else if let Some(name) = name {
                    command::services::stop(&name).await
                } else {
                    anyhow::bail!("Specify a service name or --all");
                }
            }
            ServicesSubcommand::Restart { name } => {
                command::services::restart(&name).await
            }
            ServicesSubcommand::Status { name } => {
                command::services::status(name.as_deref()).await
            }
            ServicesSubcommand::Logs { name } => {
                command::services::logs(name.as_deref()).await
            }
        },
    }
}

/// Commands that don't need agent snapshot regeneration.
fn is_no_agent_command(cmd: &str) -> bool {
    matches!(
        cmd,
        "serve"
            | "watch"
            | "build"
            | "clean"
            | "bench"
            | "test"
            | "fmt"
            | "add"
    )
}

/// Main entry point for the CLI, handling both standalone and cargo subcommand modes.
pub fn main_entry() {
    let builder = std::thread::Builder::new()
        .name("montrs-cli".to_string())
        .stack_size(32 * 1024 * 1024);
    match builder.spawn(run_main) {
        Ok(handle) => {
            if handle.join().is_err() {
                std::process::exit(101);
            }
        }
        Err(error) => {
            eprintln!("Failed to start MontRS CLI thread: {error}");
            std::process::exit(1);
        }
    }
}

fn run_main() {
    let args: Vec<String> = std::env::args().collect();

    // Agent: Autogenerate .agent folder on every CLI interaction (even before parsing)
    if let Ok(cwd) = std::env::current_dir() {
        let agent_manager = montrs_agent::AgentManager::new(&cwd);
        let app_name = std::fs::read_to_string("montrs.toml")
            .ok()
            .and_then(|c| toml::from_str::<toml::Table>(&c).ok())
            .and_then(|v| {
                v.get("project")
                    .and_then(|p| p.get("name"))
                    .and_then(|n| n.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "app".to_string());

        // Initialize .agent if it doesn't exist
        if !agent_manager.agent_dir().exists()
            && let Err(e) = agent_manager.ensure_dir()
        {
            eprintln!("Warning: Failed to create .agent directory: {}", e);
        }

        // Agent: Update tools and snapshot if we are in an existing project
        if args.len() > 1 && args[1] != "new" && !is_no_agent_command(&args[1])
        {
            // Check if we're in a MontRS project before doing agent work
            if cwd.join("montrs.toml").exists()
                || cwd.join("Cargo.toml").exists()
            {
                if let Err(e) = agent_manager.write_tools_spec() {
                    eprintln!("Warning: Failed to update tools spec: {}", e);
                }

                match agent_manager.generate_snapshot(&app_name) {
                    Ok(snapshot) => {
                        if let Err(e) =
                            agent_manager.write_snapshot(&snapshot, "json")
                        {
                            eprintln!(
                                "Agent: Failed to write JSON snapshot: {}",
                                e
                            );
                        }
                    }
                    Err(_) => {
                        // Silent failure for snapshot generation in non-project dirs
                    }
                }
            }
        }
    }

    // Determine if we are being run as a cargo subcommand or standalone
    let cli = if args.get(1).map(|s| s.as_str()) == Some("montrs") {
        CargoCli::parse().montrs_cli()
    } else {
        MontrsCli::parse()
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime");

    if let Err(e) = rt.block_on(run(cli)) {
        use console::style;

        // Check if the error implements AgentError
        let mut reported = false;
        if let Ok(cwd) = std::env::current_dir() {
            let agent_manager = montrs_agent::AgentManager::new(&cwd);

            // Try to find if it's a CliError or other AgentError
            if let Some(agent_err) = e.downcast_ref::<error::CliError>() {
                eprintln!(
                    "{}[{}]: {}",
                    style("error").red().bold(),
                    style(agent_err.error_code()).yellow().bold(),
                    style(agent_err).bold()
                );
                eprintln!(
                    "  {} {}",
                    style("help:").cyan().bold(),
                    agent_err.explanation()
                );

                let fixes = agent_err.suggested_fixes();
                if !fixes.is_empty() {
                    eprintln!(
                        "  {} suggested fixes:",
                        style("hint:").green().bold()
                    );
                    for fix in fixes {
                        eprintln!("    - {}", fix);
                    }
                }

                let docs = agent_err.documentation_refs();
                if !docs.is_empty() {
                    eprintln!(
                        "  {} related framework rules:",
                        style("rules:").magenta().bold()
                    );
                    for doc in docs {
                        eprintln!("    - {}", style(doc).underlined());
                    }
                }

                let _ = agent_manager.report_agent_error(agent_err);
                reported = true;
            }
        }

        if !reported {
            eprintln!("{} Error: {:?}", style("✘").red().bold(), e);

            // Agent: Report error to .agent/errorfile.json
            if let Ok(cwd) = std::env::current_dir() {
                let agent_manager = montrs_agent::AgentManager::new(&cwd);
                let _ = agent_manager.report_error(format!("{:?}", e));
            }
        }

        std::process::exit(1);
    } else {
        // Agent: On success, check if we resolved any active errors
        if let Ok(cwd) = std::env::current_dir() {
            let agent_manager = montrs_agent::AgentManager::new(&cwd);
            let diff = agent_manager.generate_diff();
            if let Err(err) = agent_manager.auto_resolve_active_errors(
                "Build/Command succeeded".to_string(),
                diff,
            ) {
                eprintln!("Agent: Failed to resolve active errors: {}", err);
            }
        }
    }
}

impl CargoCli {
    pub fn montrs_cli(self) -> MontrsCli {
        match self {
            CargoCli::Montrs(cli) => cli,
        }
    }
}

#[cfg(test)]
mod alias_tests {
    use super::{Commands, MontrsCli};
    use clap::Parser;

    #[test]
    fn install_alias_i_parses_like_install() {
        let short = MontrsCli::try_parse_from(["montrs", "i"])
            .expect("`montrs i` should parse");
        assert!(matches!(short.command, Commands::Install { .. }));

        let long =
            MontrsCli::try_parse_from(["montrs", "install", "--dry-run"])
                .expect("`montrs install --dry-run` should parse");
        assert!(matches!(
            long.command,
            Commands::Install { dry_run: true, .. }
        ));
    }
}
