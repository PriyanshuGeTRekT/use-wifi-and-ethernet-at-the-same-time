use anyhow::Result;
use clap::{Parser, Subcommand};
use lanefuse_engine::{config::*, engine::Engine, safety, speed, split, sysproxy, watch::{human, Watch}};
use std::{path::PathBuf, time::Duration};

/// Use Wi-Fi, Ethernet and phone data at the same time.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the internet connections this computer has.
    Links,
    /// Fuse them: opens a local SOCKS5 and HTTP proxy that spreads connections over all links.
    Run {
        #[arg(long, default_value_t = 7799)]
        port: u16,
        /// fastest, even, low-latency or failover
        #[arg(long, default_value = "fastest")]
        mode: String,
        /// network, cloudflare, quad9 or ad-guard
        #[arg(long, default_value = "network")]
        dns: String,
        /// Also point the system proxy at it while it runs.
        #[arg(long)]
        system_proxy: bool,
        /// Stop after this many seconds.
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Measure each link alone, then all together.
    Test,
    /// Download one file over all links at once.
    Get {
        url: String,
        #[arg(long, short, default_value = ".")]
        dir: PathBuf,
    },
    /// Show which programs used data, and who they are talking to.
    Apps {
        /// Look back this many days. 0 is today.
        #[arg(long, default_value_t = 0)]
        days: u32,
        /// First watch every byte for this many seconds (Windows asks for permission).
        #[arg(long)]
        exact: Option<u64>,
    },
    /// Stop a program from going online with the Windows firewall (asks for permission).
    #[cfg(windows)]
    Block {
        /// Full path of the program's .exe file.
        path: String,
        /// Let it go online again.
        #[arg(long)]
        undo: bool,
    },
    /// Check this computer and its networks for common problems.
    Check,
    /// Put the system proxy back after a crash.
    RestoreProxy,
}

fn parse<T: for<'a> serde::Deserialize<'a>>(kebab: &str) -> Result<T> {
    let mut up = false;
    let camel: String = kebab.chars().filter_map(|c| if c == '-' { up = true; None } else if std::mem::take(&mut up) { Some(c.to_ascii_uppercase()) } else { Some(c) }).collect();
    serde_json::from_value(serde_json::Value::String(camel)).map_err(|_| anyhow::anyhow!("unknown choice: {kebab}"))
}

/// Ctrl+C, a closed console window, or the end of the session.
async fn stopped() {
    #[cfg(windows)]
    {
        use tokio::signal::windows::*;
        let (Ok(mut close), Ok(mut off), Ok(mut stop)) = (ctrl_close(), ctrl_shutdown(), ctrl_break()) else { return std::future::pending().await };
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = close.recv() => {}, _ = off.recv() => {}, _ = stop.recv() => {} }
    }
    #[cfg(unix)]
    {
        use tokio::signal::unix::*;
        let (Ok(mut term), Ok(mut hup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) else { return std::future::pending().await };
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {}, _ = hup.recv() => {} }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    if sysproxy::flags() {
        return Ok(());
    }
    // Windows starts this program a second time as administrator for `apps --exact`.
    #[cfg(windows)]
    if let [_, flag, port, token] = &std::env::args().collect::<Vec<_>>()[..] {
        if flag == "--exact-monitor" {
            return lanefuse_engine::exact::helper(port.parse()?, token);
        }
    }
    let args = Args::parse();
    let e = Engine::new(Config::load());
    let print = |v: serde_json::Value| println!("{v:#}");
    match args.cmd {
        Cmd::Links => {
            e.start();
            tokio::time::sleep(Duration::from_secs(3)).await;
            let s = e.snapshot();
            if args.json {
                print(serde_json::to_value(&s)?);
                return Ok(());
            }
            for l in &s.links {
                let p = l.public.as_ref().map(|p| format!("{} ({})", p.isp, p.country)).unwrap_or_default();
                println!("{:<14} {:?}  {}  {} Mbps link  ping {:.0} ms  {}  {}", l.info.name, l.info.kind, l.info.ip, l.info.link_mbps, l.ping.unwrap_or(0.0), if l.up { "up" } else { "down" }, p);
            }
            if let Some(v) = &s.vpn {
                println!("Note: the VPN \"{v}\" is on. What LaneFuse combines goes around it.");
            }
            if !s.shared_line.is_empty() {
                println!("Note: some of these share one internet line, so their speeds won't add up.");
            }
        }
        Cmd::Run { port, mode, dns, system_proxy, seconds } => {
            // Choices given here are for this run only; settings.json stays as it is.
            let e = Engine::new(Config { port, mode: parse(&mode)?, dns: parse(&dns)?, system_proxy, ..Config::load() });
            e.start();
            let port = e.fuse_on().await?;
            println!("LaneFuse is on: SOCKS5 and HTTP proxy at 127.0.0.1:{port}. Press Ctrl+C to stop.");
            if system_proxy && !e.snapshot().proxy_on {
                println!("LaneFuse can't set the proxy on this desktop by itself. Enter this address in your system's network settings.");
            }
            let end = async { match seconds { Some(s) => tokio::time::sleep(Duration::from_secs(s)).await, None => std::future::pending().await } };
            tokio::select! { _ = stopped() => {}, _ = end => {} }
            for l in e.snapshot().links {
                println!("{:<14} {} received, {} sent through LaneFuse", l.info.name, human(l.fused_rx), human(l.fused_tx));
            }
            e.fuse_off().await;
            e.save();
        }
        Cmd::Test => {
            e.start();
            tokio::time::sleep(Duration::from_secs(2)).await;
            let r = speed::run(&e, None, |_| {}).await?;
            if args.json {
                print(serde_json::to_value(&r)?);
                return Ok(());
            }
            for l in &r.links {
                println!("{:<14} {:>7.1} down {:>7.1} up Mbps   ping {:.0} ms ({:.0} when busy)", l.name, l.down, l.up, l.ping, l.busy_ping);
            }
            println!("{:<14} {:>7.1} down {:>7.1} up Mbps   {:.2}x the best single link   ({} used)", "Together", r.down, r.up, r.gain(), human(r.bytes));
        }
        Cmd::Get { url, dir } => {
            e.start(); // notices a link that dies or reaches its data limit
            let d = split::start(&e, &url, &dir)?;
            let quit = stopped();
            tokio::pin!(quit);
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    _ = &mut quit, if !d.stop.is_cancelled() => d.stop.cancel(),
                }
                let v = d.view();
                match v.state {
                    split::State::Starting => {}
                    split::State::Running => eprint!("\r{} of {}  {}/s   ", human(v.done), human(v.size), human(v.rate as u64)),
                    split::State::Done if v.sha256.is_empty() => {}
                    split::State::Done => {
                        eprintln!();
                        let names = |id: &str| e.link(id).map(|l| l.info().name).unwrap_or_default();
                        let by: Vec<String> = v.by_link.iter().map(|(k, n)| format!("{} {}", names(k), human(*n))).collect();
                        println!("{}\n{} in {:.1} s ({:.0} Mbps): {}\nsha256 {}", v.path, human(v.size), v.seconds, v.size as f64 * 8e-6 / v.seconds, by.join(", "), v.sha256);
                        return Ok(());
                    }
                    split::State::Stopped => return Ok(()),
                    split::State::Failed(why) => anyhow::bail!(why),
                }
            }
        }
        Cmd::Apps { days, exact } => {
            let w = Watch::new(e);
            if let Some(s) = exact {
                #[cfg(windows)]
                w.exact_start()?;
                eprintln!("Counting for {s} seconds...");
                // Outside Windows every connection is asked again and again, because its figures end with it.
                let end = std::time::Instant::now() + Duration::from_secs(s);
                while std::time::Instant::now() < end {
                    tokio::time::sleep(Duration::from_millis(if cfg!(windows) { 1000 } else { 850 })).await;
                    #[cfg(not(windows))]
                    w.apps(days);
                }
            }
            let first = w.apps(days);
            tokio::time::sleep(Duration::from_millis(2500)).await;
            let list = if first.is_empty() { first } else { w.apps(days) };
            if args.json {
                print(serde_json::to_value(&list)?);
                return Ok(());
            }
            println!("{:<34} {:>9} {:>9} {:>9}/s  {:<9} {}", "Program", "Received", "Sent", "Now", "Signed", "Talking to");
            for a in list.iter().take(40) {
                let mut who: Vec<&str> = a.peers.iter().map(|p| if p.host.is_empty() { p.org.as_str() } else { p.host.as_str() }).filter(|s| !s.is_empty()).collect();
                let mut seen = std::collections::HashSet::new();
                who.retain(|w| seen.insert(*w));
                who.truncate(3);
                println!("{:<34} {:>9} {:>9} {:>9}/s  {:<9} {}", a.name.chars().take(34).collect::<String>(), human(a.rx), human(a.tx), human((a.rx_rate + a.tx_rate) as u64), format!("{:?}", a.trust), who.join(", "));
            }
        }
        Cmd::Check => {
            e.start();
            let c = safety::run(&Watch::new(e)).await;
            if args.json {
                print(serde_json::to_value(&c)?);
                return Ok(());
            }
            for x in c {
                println!("[{:^7}] {}\n          {}", format!("{:?}", x.verdict), x.title, x.text);
            }
        }
        #[cfg(windows)]
        Cmd::Block { path, undo } => {
            safety::firewall_block(&path, !undo)?;
            println!("{path} {}", if undo { "may go online again." } else { "can no longer go online." });
        }
        Cmd::RestoreProxy => {
            sysproxy::restore()?;
            sysproxy::tidy(Config::load().port); // also when the saved setting is lost
            println!("Done.");
        }
    }
    Ok(())
}
