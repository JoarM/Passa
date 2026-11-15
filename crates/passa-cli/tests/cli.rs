//! Runs the real `passa-cli` binary: one process listens, another sends.

use std::fs;
use std::io::Write;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_passa-cli");

/// Options that keep a node on loopback with no network discovery.
fn local(data_dir: &Path) -> Vec<String> {
    vec![
        "--data-dir".into(),
        data_dir.display().to_string(),
        "--bind".into(),
        "127.0.0.1".into(),
        "--port".into(),
        "0".into(),
        "--no-mdns".into(),
        "--no-udp".into(),
    ]
}

fn run(args: &[String]) -> Output {
    Command::new(BIN).args(args).output().unwrap()
}

/// A listening node and its output, line by line.
struct Listener {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Listener {
    fn start(data_dir: &Path, folder: &Path, extra: &[&str]) -> (Self, u16) {
        let mut args = local(data_dir);
        args.extend([
            "--name".into(),
            "Receiver".into(),
            "listen".into(),
            "--folder".into(),
            folder.display().to_string(),
        ]);
        args.extend(extra.iter().map(|s| s.to_string()));
        let mut child = Command::new(BIN)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        let mut listener = Self {
            child,
            stdin,
            lines,
        };
        let line = listener.wait_for("Listening on port ");
        let port = line.rsplit(' ').next().unwrap().parse().unwrap();
        (listener, port)
    }

    /// Waits for a line containing `text`. Prompts have no line break, so
    /// the next output shares their line.
    fn wait_for(&mut self, text: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no line containing {text:?}"));
            if line.contains(text) {
                return line;
            }
        }
    }

    fn answer(&mut self, text: &str) {
        writeln!(self.stdin, "{text}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn exit_success(&mut self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.success();
            }
            assert!(Instant::now() < deadline, "listener didn't exit");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[test]
fn send_to_a_listener() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("inbox");
    let (mut listener, port) = Listener::start(
        &dir.path().join("receiver"),
        &inbox,
        &["--accept-all", "--once"],
    );

    let outbox = dir.path().join("outbox");
    fs::create_dir_all(outbox.join("Album/sub")).unwrap();
    fs::write(outbox.join("Album/a.txt"), b"alpha").unwrap();
    fs::write(outbox.join("Album/sub/b.bin"), vec![3u8; 200_000]).unwrap();
    fs::write(outbox.join("single.txt"), b"single").unwrap();

    let mut args = local(&dir.path().join("sender"));
    args.extend([
        "--name".into(),
        "Sender".into(),
        "send".into(),
        format!("127.0.0.1:{port}"),
        outbox.join("Album").display().to_string(),
        outbox.join("single.txt").display().to_string(),
    ]);
    let output = run(&args);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // Three files; the folders Album and Album/sub aren't counted.
    assert!(stdout.contains("Offering 3 files"), "{stdout}");
    assert!(stdout.contains("Completed: 3 files"), "{stdout}");

    // The listener showed the offer with the sender's name, then exited.
    let offer = listener.wait_for("Sender (");
    assert!(offer.contains("wants to send 3 files"), "{offer}");
    listener.wait_for("Completed: 3 files");
    assert!(listener.exit_success());

    assert_eq!(fs::read(inbox.join("Album/a.txt")).unwrap(), b"alpha");
    assert_eq!(
        fs::read(inbox.join("Album/sub/b.bin")).unwrap().len(),
        200_000
    );
    assert_eq!(fs::read(inbox.join("single.txt")).unwrap(), b"single");
}

#[test]
fn info_and_trust_store() {
    let dir = tempfile::tempdir().unwrap();
    let mut args = local(dir.path());
    args.push("info".into());
    let first = run(&args);
    assert!(first.status.success());
    let first = String::from_utf8_lossy(&first.stdout).into_owned();
    assert!(first.contains("Fingerprint: "), "{first}");

    // The identity is kept between runs.
    let second = run(&args);
    assert_eq!(String::from_utf8_lossy(&second.stdout), first);

    let mut args = local(dir.path());
    args.push("trusted".into());
    let trusted = run(&args);
    assert!(String::from_utf8_lossy(&trusted.stdout).contains("No trusted or blocked devices."));

    // Blocking needs the full device ID for a device not in the store.
    let mut args = local(dir.path());
    args.extend(["block".into(), "abcd".into()]);
    let blocked = run(&args);
    assert!(!blocked.status.success());
    let id = "a".repeat(52);
    let mut args = local(dir.path());
    args.extend(["block".into(), id]);
    let blocked = run(&args);
    assert!(
        blocked.status.success(),
        "{}",
        String::from_utf8_lossy(&blocked.stderr)
    );
    let mut args = local(dir.path());
    args.push("trusted".into());
    let trusted = String::from_utf8_lossy(&run(&args).stdout).into_owned();
    assert!(trusted.contains("blocked"), "{trusted}");
}

#[test]
fn unknown_device_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f.txt");
    fs::write(&file, b"x").unwrap();
    let mut args = local(&dir.path().join("node"));
    args.extend([
        "send".into(),
        "Nobody".into(),
        file.display().to_string(),
        "--wait".into(),
        "1".into(),
    ]);
    let output = run(&args);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no device \"Nobody\" found"), "{stderr}");
}

#[test]
fn verify_and_trust_at_the_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let inbox = dir.path().join("inbox");
    let (mut listener, port) = Listener::start(&dir.path().join("receiver"), &inbox, &[]);
    let file = dir.path().join("hello.txt");
    fs::write(&file, b"hello").unwrap();
    let send = || {
        let mut args = local(&dir.path().join("sender"));
        args.extend([
            "--name".into(),
            "Sender".into(),
            "send".into(),
            format!("127.0.0.1:{port}"),
            file.display().to_string(),
        ]);
        Command::new(BIN)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };

    let sender = send();
    listener.wait_for("wants to send 1 file,");
    listener.answer("v");
    let line = listener.wait_for("Verification code: ");
    let code = line.rsplit(' ').next().unwrap().to_owned();
    assert_eq!(code.len(), 6, "{line}");
    listener.answer("y");
    listener.wait_for("Trusted.");
    listener.answer("y");
    listener.wait_for("Completed: 1 file");

    let output = sender.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    // The sender showed the same code.
    assert!(
        stdout.contains(&format!(
            "wants to verify this device. Verification code: {code}"
        )),
        "{stdout}"
    );

    // The next offer from the sender is accepted without asking.
    let output = send().wait_with_output().unwrap();
    assert!(output.status.success());
    listener.wait_for("Accepted automatically (trusted device).");
    assert_eq!(fs::read(inbox.join("hello (1).txt")).unwrap(), b"hello");
}
