use anyhow::Result;
use clap::{Parser, Subcommand};
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use t3_pwa::config::{AppConfig, build_probe_http_client, has_desktop_display};
use t3_pwa::domain::{Language, LanguagePreference};
use t3_pwa::listener::run_listener_loop;
use t3_pwa::menubar::run_menubar;
use t3_pwa::proxy::build_router;
use t3_pwa::state::AppState;
use t3_pwa::t3::T3Client;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "t3-pwa",
    version,
    about = "macOS menu bar reverse proxy, T3 Code WS monitor, and Declarative Web Push companion"
)]
struct Cli {
    /// Path to TOML config file (defaults to ~/Library/Application Support/t3-pwa/config.toml)
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start reverse proxy, background WS listener, and macOS menu bar UI (default)
    Run {
        /// Run in headless CLI mode without macOS menu bar UI
        #[arg(long)]
        headless: bool,
        /// Override local listen address (e.g. 127.0.0.1:3774)
        #[arg(long)]
        listen: Option<String>,
        /// Override upstream T3 Code base URL (e.g. http://127.0.0.1:3773)
        #[arg(long)]
        upstream: Option<String>,
        /// Override UI & notification language (`auto`, `en`, or `zh`)
        #[arg(long)]
        language: Option<String>,
        /// Auto-pair with local T3 Code CLI (`t3 pair`) on startup if unpaired
        #[arg(long)]
        auto_pair: bool,
    },
    /// Pair t3-pwa with local T3 Code (deletes previous t3-pwa pairings after confirmation)
    Pair {
        /// Optional one-time pairing token from T3 Code (omit to invoke local `t3 pair` automatically)
        #[arg(long)]
        token: Option<String>,
        /// Override upstream T3 Code base URL
        #[arg(long)]
        upstream: Option<String>,
        /// Skip interactive confirmation prompt when replacing an existing pairing
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Print effective configuration, local T3 Code reachability, and subscription summary
    Status,
    /// Send a test Web Push notification to all stored subscriptions
    TestPush,
    /// Write default config.toml if missing and print its path
    InitConfig,
}

fn confirm_replace_existing_pairing(lang: Language) -> Result<bool> {
    match lang {
        Language::Zh => print!(
            "检测到已有 T3 Code 配对。继续将建立新连接并删除 T3 Code 中之前的旧 t3-pwa 配对，确认继续? [y/N]: "
        ),
        Language::En => print!(
            "Existing T3 Code pairing detected. Continuing will create a new pairing and revoke previous t3-pwa pairings. Continue? [y/N]: "
        ),
    }
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    let trimmed = answer.trim();
    Ok(trimmed.eq_ignore_ascii_case("y") || trimmed.eq_ignore_ascii_case("yes"))
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("t3_pwa=info")),
        )
        .init();

    let cli = Cli::parse();
    let mut config = AppConfig::load(cli.config.as_deref())?;

    let command = cli.command.unwrap_or(Commands::Run {
        headless: false,
        listen: None,
        upstream: None,
        language: None,
        auto_pair: false,
    });

    match command {
        Commands::InitConfig => {
            let path = config.save_default_if_missing(cli.config.as_deref())?;
            println!("{}", path.display());
            Ok(())
        }
        Commands::Pair {
            token,
            upstream,
            yes,
        } => {
            if let Some(u) = upstream {
                config.upstream_url = u;
                config.normalize_and_validate()?;
            }
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                let state = AppState::new(config)?;
                if state.has_t3_access_token()
                    && !yes
                    && !confirm_replace_existing_pairing(state.effective_language())?
                {
                    println!("Pairing replacement cancelled.");
                    return Ok(());
                }
                if let Some(tok) = token {
                    let outcome = state.pair_with_token(&tok).await?;
                    println!(
                        "Paired with T3 Code (cleaned up {} previous t3-pwa pairing(s)); token expires {}",
                        outcome.revoked_previous,
                        outcome.expires_at.to_rfc3339()
                    );
                } else {
                    let msg = state.pair_via_local_t3_cli().await?;
                    println!("{msg}");
                }
                Ok(())
            })
        }
        Commands::Status => {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                let state = AppState::new(config)?;
                let probe_t3 = T3Client::new(&state.config.upstream_url, build_probe_http_client()?);
                let has_t3_token = state.has_t3_access_token();
                let subs = state.public_subscriptions();
                println!("Listen addr   : http://{}", state.config.listen_addr);
                println!("Upstream URL  : {}", state.config.upstream_url);
                println!("Data dir      : {}", state.config.data_dir.display());
                println!("VAPID pub key : {}", state.vapid_public_key_b64());
                println!(
                    "T3 token      : {}",
                    if has_t3_token { "configured" } else { "not paired" }
                );
                println!("Subscriptions : {}", subs.len());
                match probe_t3.fetch_environment_descriptor().await {
                    Ok(desc) => {
                        println!(
                            "Upstream T3   : reachable (env={}, label={}, version={}, proto={:?})",
                            desc.environment_id,
                            desc.label.as_deref().unwrap_or("-"),
                            desc.server_version.as_deref().unwrap_or("-"),
                            desc.orchestration_protocol_version
                        );
                    }
                    Err(err) => {
                        println!("Upstream T3   : unreachable ({err})");
                    }
                }
                Ok(())
            })
        }
        Commands::TestPush => {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                let state = AppState::new(config)?;
                let report = state.send_test_push().await?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                Ok(())
            })
        }
        Commands::Run {
            headless,
            listen,
            upstream,
            language,
            auto_pair,
        } => {
            if let Some(l) = listen {
                config.listen_addr = l;
            }
            if let Some(u) = upstream {
                config.upstream_url = u;
            }
            if let Some(lang) = language {
                config.language = LanguagePreference::parse_or_default(&lang)
                    .as_str()
                    .to_string();
            }
            config.normalize_and_validate()?;
            let _ = config.save_default_if_missing(cli.config.as_deref());

            let rt = tokio::runtime::Runtime::new()?;
            let state = AppState::new(config)?;
            let listen_addr: SocketAddr = state.config.listen_addr.parse()?;

            info!(
                listen = %state.config.listen_addr,
                upstream = %state.config.upstream_url,
                language = %state.effective_language().as_str(),
                pairing_code = %state.current_pairing_code(),
                "starting t3-pwa"
            );

            if auto_pair {
                let st = Arc::clone(&state);
                rt.spawn(async move {
                    if !st.has_t3_access_token()
                        && let Err(err) = st.pair_via_local_t3_cli().await
                    {
                        tracing::warn!("auto-pair failed: {err}");
                    }
                });
            }

            // Start reverse proxy + /_t3pwa API server
            let proxy_state = Arc::clone(&state);
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind(listen_addr).await?;
                let router = build_router(proxy_state);
                tokio::spawn(async move {
                    if let Err(err) = axum::serve(listener, router).await {
                        tracing::error!(error = %err, "proxy server exited with error");
                    }
                });
                Ok::<(), anyhow::Error>(())
            })?;

            // Start background T3 Code WS listener
            let listener_state = Arc::clone(&state);
            rt.spawn(async move {
                run_listener_loop(listener_state).await;
            });

            let run_headless = |state: &AppState, rt: &tokio::runtime::Runtime| {
                println!("t3-pwa running in headless mode");
                println!("  Proxy        : http://{}", state.config.listen_addr);
                println!("  Upstream     : {}", state.config.upstream_url);
                println!("  Language     : {}", state.effective_language().as_str());
                println!("  PWA PairCode : {}", state.current_pairing_code());
                println!("  PWA Panel    : {}", state.config.local_panel_url());
                rt.block_on(async {
                    let _ = tokio::signal::ctrl_c().await;
                });
            };

            if headless || !has_desktop_display() {
                run_headless(&state, &rt);
                Ok(())
            } else {
                let handle = rt.handle().clone();
                if let Err(err) = run_menubar(Arc::clone(&state), handle) {
                    if cfg!(target_os = "macos") {
                        return Err(err);
                    }
                    tracing::warn!(error = %err, "system tray unavailable; falling back to headless mode");
                    run_headless(&state, &rt);
                }
                Ok(())
            }
        }
    }
}
