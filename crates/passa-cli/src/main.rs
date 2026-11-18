//! Development node (architecture.md §3.9).
//!
//! A command-line front end for `passa-core`, used for cross-machine
//! testing and debugging without a platform UI. It isn't shipped to users.
//!
//! ```text
//! passa-cli listen                     receive files (asks before each offer)
//! passa-cli send <device> <paths>...   send files and folders
//! passa-cli devices                    list devices on the network
//! passa-cli info | trusted | untrust <device> | block <device>
//! ```

mod format;
mod lookup;

use std::io::{self, BufRead, Write};
use std::net::IpAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use passa_core::{
    BindOptions, CoreConfig, CoreError, DeviceId, DeviceType, DiscoveryMode, Event, EventListener,
    MdnsConfig, OfferSummary, PassaCore, SendItem, TransferOutcome, TrustState, UdpConfig,
};
use passa_identity::FileSecretStore;

use lookup::Target;

#[derive(Debug, Parser)]
#[command(name = "passa-cli", version, about = "Passa development node")]
struct Cli {
    /// Where the identity, settings and trust store are kept. Use a
    /// different folder to run two nodes on one machine.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    /// Device name to use (saved for next time).
    #[arg(long, global = true)]
    name: Option<String>,

    /// Listen on this address only, e.g. 127.0.0.1. Default: all.
    #[arg(long, global = true)]
    bind: Option<IpAddr>,

    /// QUIC port. Default: 47470, or any free port if it's taken.
    #[arg(long, global = true)]
    port: Option<u16>,

    /// Don't use mDNS.
    #[arg(long, global = true)]
    no_mdns: bool,

    /// Don't use UDP announcements.
    #[arg(long, global = true)]
    no_udp: bool,

    /// Print every device found or lost.
    #[arg(long, short, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Receive files. Asks before accepting offers from unknown devices.
    Listen {
        /// Where to save received files (saved for next time).
        #[arg(long)]
        folder: Option<PathBuf>,
        /// Accept every offer without asking. For scripted tests.
        #[arg(long)]
        accept_all: bool,
        /// Exit after the first transfer ends.
        #[arg(long)]
        once: bool,
    },
    /// Send files and folders to a device.
    Send {
        /// Device name, short fingerprint, device ID, IP[:port], host name
        /// or passa:// link.
        device: String,
        /// Files and folders to send.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// How long to look for the device, in seconds.
        #[arg(long, default_value_t = 5)]
        wait: u64,
        /// With a passa:// link: trust the device (the QR code was scanned
        /// in person).
        #[arg(long)]
        trust: bool,
    },
    /// List devices found on the network.
    Devices {
        /// How long to look, in seconds.
        #[arg(long, default_value_t = 3)]
        wait: u64,
    },
    /// Show this device's name and identity.
    Info,
    /// List trusted and blocked devices.
    Trusted,
    /// Stop trusting (or unblock) a device.
    Untrust { device: String },
    /// Block a device: its offers are declined without asking.
    Block { device: String },
}

/// Sends events to the main thread.
struct Forward(Sender<Event>);

impl EventListener for Forward {
    fn on_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    let data_dir = cli.data_dir.clone().unwrap_or_else(default_data_dir);
    let (core, events) = open(&cli, &data_dir)?;
    if let Some(name) = &cli.name {
        core.set_device_name(name.clone());
        // Applied by the engine; wait so `info` shows the new name.
        let deadline = Instant::now() + Duration::from_secs(2);
        while core.this_device().name != name.trim() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let node = Node {
        core,
        events,
        verbose: cli.verbose,
    };
    match cli.command {
        Command::Listen {
            folder,
            accept_all,
            once,
        } => {
            if let Some(folder) = folder {
                node.core.set_receive_folder(folder);
            }
            node.core.start();
            node.listen(accept_all, once)
        }
        Command::Send {
            device,
            paths,
            wait,
            trust,
        } => {
            node.core.start();
            node.send(&device, paths, Duration::from_secs(wait), trust)
        }
        Command::Devices { wait } => {
            node.core.start();
            node.devices(Duration::from_secs(wait))
        }
        Command::Info => {
            let me = node.core.this_device();
            println!("Name:        {}", me.name);
            println!("Fingerprint: {}", me.id.display());
            println!("Device ID:   {}", me.id.device_id());
            println!("Data folder: {}", data_dir.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Trusted => {
            let devices = node.core.trusted_devices();
            if devices.is_empty() {
                println!("No trusted or blocked devices.");
            }
            for device in devices {
                println!(
                    "{:<24} {}  {}",
                    device.name,
                    device.id.display(),
                    format::trust(device.trust)
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Untrust { device } => node.set_trust(&device, TrustState::Unknown),
        Command::Block { device } => node.set_trust(&device, TrustState::Blocked),
    }
}

fn open(cli: &Cli, data_dir: &std::path::Path) -> Result<(PassaCore, Receiver<Event>), String> {
    let discovery = if cli.no_mdns || cli.no_udp {
        DiscoveryMode::Custom {
            mdns: (!cli.no_mdns).then(MdnsConfig::default),
            udp: (!cli.no_udp).then(UdpConfig::default),
        }
    } else {
        DiscoveryMode::Network
    };
    let config = CoreConfig {
        data_dir: data_dir.to_path_buf(),
        default_device_name: default_device_name(),
        device_type: DeviceType::Desktop,
        os: os_name().into(),
        app_version: passa_core::VERSION.into(),
        discovery,
        bind: BindOptions {
            ip: cli.bind,
            port: cli.port,
        },
        default_receive_folder: Some(home_dir().join("Downloads").join("Passa")),
    };
    // Development only: the key is a plain file in the data folder. The
    // apps keep it in the platform's secure storage.
    let secrets = Arc::new(FileSecretStore::new(data_dir.join("secrets")));
    let (tx, events) = channel();
    let core =
        PassaCore::new(config, Arc::new(Forward(tx)), None, secrets).map_err(|e| e.to_string())?;
    Ok((core, events))
}

struct Node {
    core: PassaCore,
    events: Receiver<Event>,
    verbose: bool,
}

impl Node {
    /// The next event, or `None` after `timeout`.
    fn next(&self, timeout: Duration) -> Option<Event> {
        match self.events.recv_timeout(timeout) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Prints events every command cares about. Returns true if handled.
    fn common(&self, event: &Event) -> bool {
        match event {
            Event::DeviceFound { device } if self.verbose => {
                println!("+ {}", format::device_line(device));
            }
            Event::DeviceLost { device } if self.verbose => {
                println!("- {}", device.short());
            }
            Event::Error { error } => eprintln!("warning: {error}"),
            Event::VerificationCode {
                device,
                code,
                requested_by_peer: true,
            } => println!(
                "{} wants to verify this device. Verification code: {code}",
                self.name_of(device)
            ),
            _ => return false,
        }
        true
    }

    fn name_of(&self, id: &DeviceId) -> String {
        self.core
            .devices()
            .into_iter()
            .find(|d| d.id == *id)
            .map(|d| d.name)
            .unwrap_or_else(|| id.short())
    }

    /// Waits for the engine to start listening and returns the port.
    fn wait_started(&self) -> Result<u16, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(port) = self.core.this_device().port {
                return Ok(port);
            }
            if Instant::now() > deadline {
                return Err("couldn't start listening".into());
            }
            if let Some(event) = self.next(Duration::from_millis(20)) {
                self.common(&event);
                if let Event::Error { error } = event {
                    return Err(error.to_string());
                }
            }
        }
    }

    fn listen(self, accept_all: bool, once: bool) -> Result<ExitCode, String> {
        let port = self.wait_started()?;
        let me = self.core.this_device();
        println!("{} ({})", me.name, me.id.display());
        println!("Listening on port {port}");
        if let Some(uri) = self.core.pairing_uri() {
            println!("Pairing link: {uri}");
        }
        let _ = io::stdout().flush();

        let mut progress = Progress::default();
        loop {
            let Some(event) = self.next(Duration::from_secs(3600)) else {
                continue;
            };
            if self.common(&event) {
                continue;
            }
            match event {
                Event::IncomingOffer { transfer, offer } => {
                    print_offer(&offer);
                    let accept = accept_all || self.ask(&offer);
                    self.core.respond_to_offer(transfer, accept);
                }
                Event::OfferAutoAccepted { offer, .. } => {
                    print_offer(&offer);
                    println!("Accepted automatically (trusted device).");
                }
                Event::OfferResolved {
                    accepted: false,
                    reason: Some(reason),
                    ..
                } => println!("Offer {}.", format::decline_reason(reason)),
                Event::TransferProgress {
                    bytes_done,
                    bytes_total,
                    bytes_per_sec,
                    ..
                } => progress.show(bytes_done, bytes_total, bytes_per_sec),
                Event::FileFinished {
                    path,
                    error: Some(error),
                    ..
                } => {
                    progress.clear();
                    println!("  {path}: {}", format::file_failure(error));
                }
                Event::TransferFinished { outcome, .. } => {
                    progress.clear();
                    println!("{}", format::outcome(&outcome));
                    if once {
                        return Ok(exit_code(&outcome));
                    }
                }
                _ => {}
            }
        }
    }

    /// Asks the user about an offer. `v` compares verification codes and
    /// trusts the sender first.
    fn ask(&self, offer: &OfferSummary) -> bool {
        loop {
            let answer = prompt("Accept? [y]es, [n]o, [v]erify and trust the sender: ");
            match answer.as_str() {
                "y" | "yes" => return true,
                "n" | "no" | "" => return false,
                "v" | "verify" => self.verify(offer.sender),
                _ => {}
            }
        }
    }

    fn verify(&self, device: DeviceId) {
        if let Err(error) = self.core.trust_device(device) {
            println!("Can't verify: {error}");
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let Some(event) = self.next(Duration::from_millis(100)) else {
                continue;
            };
            match event {
                Event::VerificationCode {
                    code,
                    requested_by_peer: false,
                    ..
                } => {
                    println!("Verification code: {code}");
                    let answer = prompt("Does the other device show the same code? [y]es, [n]o: ");
                    let matched = answer == "y" || answer == "yes";
                    self.core.confirm_verification(device, matched);
                    if matched {
                        println!("Trusted. Its offers will be accepted automatically.");
                    } else {
                        println!("Not trusted. The codes must match.");
                    }
                    return;
                }
                Event::TrustChanged {
                    state: TrustState::Trusted,
                    ..
                } => {
                    println!("Already trusted.");
                    return;
                }
                other => {
                    self.common(&other);
                }
            }
        }
        println!("No verification code arrived.");
    }

    fn send(
        self,
        target: &str,
        paths: Vec<PathBuf>,
        wait: Duration,
        trust: bool,
    ) -> Result<ExitCode, String> {
        self.wait_started()?;
        let device = self.find(target, wait, trust)?;
        let items = paths
            .into_iter()
            .map(|path| SendItem::Path { path })
            .collect();
        let id = self.core.send(device, items).map_err(|e| e.to_string())?;

        let mut progress = Progress::default();
        loop {
            let Some(event) = self.next(Duration::from_secs(3600)) else {
                continue;
            };
            if self.common(&event) {
                continue;
            }
            match event {
                Event::SendStarted {
                    transfer,
                    file_count,
                    total_size,
                    skipped,
                    ..
                } if transfer == id => {
                    println!(
                        "Offering {} ({}) to {}...",
                        format::files(file_count),
                        format::size(total_size),
                        self.name_of(&device)
                    );
                    for path in skipped {
                        println!("  skipped {path}");
                    }
                }
                Event::OfferResolved {
                    transfer,
                    accepted: true,
                    ..
                } if transfer == id => println!("Accepted."),
                Event::TransferProgress {
                    transfer,
                    bytes_done,
                    bytes_total,
                    bytes_per_sec,
                } if transfer == id => progress.show(bytes_done, bytes_total, bytes_per_sec),
                Event::FileFinished {
                    transfer,
                    path,
                    error: Some(error),
                } if transfer == id => {
                    progress.clear();
                    println!("  {path}: {}", format::file_failure(error));
                }
                Event::TransferFinished {
                    transfer, outcome, ..
                } if transfer == id => {
                    progress.clear();
                    println!("{}", format::outcome(&outcome));
                    return Ok(exit_code(&outcome));
                }
                _ => {}
            }
        }
    }

    /// Finds the device to send to.
    fn find(&self, target: &str, wait: Duration, trust: bool) -> Result<DeviceId, String> {
        match lookup::classify(target) {
            Target::Uri(uri) => {
                let id = self
                    .core
                    .connect_uri(&uri, trust)
                    .map_err(|e| e.to_string())?;
                self.wait_for(|| self.core.devices().iter().any(|d| d.id == id), wait)?;
                Ok(id)
            }
            Target::Address(address) => self.connect(&address),
            Target::Query(query) => {
                let deadline = Instant::now() + wait;
                loop {
                    let devices = self.core.devices();
                    match lookup::find(&devices, &query).as_slice() {
                        [device] => return Ok(device.id),
                        [] => {}
                        several => {
                            let mut message = format!("\"{query}\" matches several devices:");
                            for device in several {
                                message.push_str(&format!("\n  {}", format::device_line(device)));
                            }
                            message.push_str("\nUse the fingerprint instead.");
                            return Err(message);
                        }
                    }
                    if Instant::now() > deadline {
                        break;
                    }
                    if let Some(event) = self.next(Duration::from_millis(100)) {
                        self.common(&event);
                    }
                }
                if lookup::looks_like_host(&query) {
                    return self.connect(&query);
                }
                let mut message = format!("no device \"{query}\" found");
                let devices = self.core.devices();
                if devices.is_empty() {
                    message.push_str(
                        ". No devices were found at all; try its IP address, \
                         or check that both are on the same network.",
                    );
                } else {
                    message.push_str(". Found:");
                    for device in devices {
                        message.push_str(&format!("\n  {}", format::device_line(&device)));
                    }
                }
                Err(message)
            }
        }
    }

    /// Connects to an address to find out which device it is.
    fn connect(&self, address: &str) -> Result<DeviceId, String> {
        let wanted = lookup::addresses_of(address);
        self.core
            .connect_address(address)
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match self.next(Duration::from_millis(100)) {
                // Only the device at that address: others are found meanwhile too.
                Some(Event::DeviceFound { device } | Event::DeviceUpdated { device })
                    if lookup::is_at(&device, &wanted) =>
                {
                    return Ok(device.id);
                }
                Some(Event::Error { error }) => return Err(error.to_string()),
                Some(other) => {
                    self.common(&other);
                }
                None => {}
            }
        }
        Err(format!("no answer from {address}"))
    }

    fn wait_for(&self, done: impl Fn() -> bool, wait: Duration) -> Result<(), String> {
        let deadline = Instant::now() + wait.max(Duration::from_secs(1));
        while !done() {
            if Instant::now() > deadline {
                return Err("timed out".into());
            }
            if let Some(event) = self.next(Duration::from_millis(50)) {
                self.common(&event);
            }
        }
        Ok(())
    }

    fn devices(self, wait: Duration) -> Result<ExitCode, String> {
        self.wait_started()?;
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            if let Some(event) = self.next(Duration::from_millis(100)) {
                self.common(&event);
            }
        }
        let devices = self.core.devices();
        if devices.is_empty() {
            println!("No devices found.");
        }
        for device in devices {
            println!("{}", format::device_line(&device));
        }
        Ok(ExitCode::SUCCESS)
    }

    fn set_trust(self, query: &str, state: TrustState) -> Result<ExitCode, String> {
        let trusted = self.core.trusted_devices();
        let id = match lookup::find_trusted(&trusted, query).as_slice() {
            [device] => device.id,
            [] => passa_core::Fingerprint::parse_device_id(query).map_err(|_| {
                format!("\"{query}\" isn't in the trust store; use the full device ID")
            })?,
            _ => return Err(format!("\"{query}\" matches several devices")),
        };
        match state {
            TrustState::Blocked => self.core.block_device(id),
            _ => self.core.untrust_device(id),
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match self.next(Duration::from_millis(100)) {
                Some(Event::TrustChanged { device, state: now }) if device == id => {
                    println!(
                        "{} is now {}.",
                        id.short(),
                        match now {
                            TrustState::Trusted => "trusted",
                            TrustState::Blocked => "blocked",
                            TrustState::Unknown => "neither trusted nor blocked",
                        }
                    );
                    return Ok(ExitCode::SUCCESS);
                }
                Some(Event::Error { error }) => return Err(error.to_string()),
                _ => {}
            }
            if self
                .core
                .trusted_devices()
                .iter()
                .any(|d| d.id == id && d.trust == state)
                || (state == TrustState::Unknown
                    && !self.core.trusted_devices().iter().any(|d| d.id == id))
            {
                println!("Nothing to change.");
                return Ok(ExitCode::SUCCESS);
            }
        }
        Err(CoreError::Stopped.to_string())
    }
}

/// One progress line, rewritten in place on stderr.
#[derive(Default)]
struct Progress {
    shown: bool,
}

impl Progress {
    fn show(&mut self, done: u64, total: u64, bytes_per_sec: u64) {
        eprint!("\r{:<60}", format::progress(done, total, bytes_per_sec));
        let _ = io::stderr().flush();
        self.shown = true;
    }

    fn clear(&mut self) {
        if self.shown {
            eprintln!();
            self.shown = false;
        }
    }
}

fn print_offer(offer: &OfferSummary) {
    println!(
        "{} ({}) wants to send {}, {}:",
        offer.sender_name,
        offer.sender.short(),
        format::files(offer.file_count),
        format::size(offer.total_size)
    );
    for name in &offer.names {
        println!("  {name}");
    }
}

fn prompt(question: &str) -> String {
    print!("{question}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    line.trim().to_ascii_lowercase()
}

fn exit_code(outcome: &TransferOutcome) -> ExitCode {
    match outcome {
        TransferOutcome::Completed { failed: 0, .. } => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn os_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        "android" => "android",
        "ios" => "ios",
        _ => "linux",
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .filter(|_| cfg!(windows))
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `%APPDATA%\Passa\cli`, `~/Library/Application Support/Passa/cli` or
/// `~/.local/share/passa/cli`.
fn default_data_dir() -> PathBuf {
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Passa").join("cli");
        }
    } else if cfg!(target_os = "macos") {
        return home_dir()
            .join("Library")
            .join("Application Support")
            .join("Passa")
            .join("cli");
    } else if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(data).join("passa").join("cli");
    }
    home_dir()
        .join(".local")
        .join("share")
        .join("passa")
        .join("cli")
}

/// The computer's name, if the environment says.
fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "passa-cli".into())
}
