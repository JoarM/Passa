# Cross-machine test (Milestone 5)

This checks that two `passa-cli` nodes on different machines and operating systems find each other and transfer files with the full trust flow, over Wi-Fi and Ethernet. It's the last step of Milestone 5 in [roadmap.md](../roadmap.md).

You need a Windows PC and a Mac on the same network. Steps marked **(W)** run on Windows, **(M)** on the Mac, and **(both)** on each.

## 1. Set up

**(both)** Install Rust with [rustup](https://rustup.rs), clone the repository, and build. The pinned toolchain (1.100.0) is installed automatically on the first build.

```sh
git clone https://github.com/JoarM/Ferry.git
cd Ferry
cargo build --release -p passa-cli
```

The binary is `target/release/passa-cli` (`target\release\passa-cli.exe` on Windows). The commands below call it `passa-cli`; use the full path or add it to your `PATH`.

**(both)** Check the identity. The fingerprint stays the same between runs.

```sh
passa-cli --name "Test PC" info      # (W)
passa-cli --name "Test Mac" info     # (M)
```

Data (identity, settings, trust store) is kept in `%APPDATA%\Passa\cli` on Windows and `~/Library/Application Support/Passa/cli` on the Mac. Received files go to `Downloads/Passa` unless you pass `--folder`.

**Firewall and permissions:** the first time `listen` runs, Windows asks whether to allow it on networks. Allow it for **private** networks. macOS may ask whether the terminal can accept incoming connections or find devices on the local network. Allow both.

## 2. Discovery

**(W)** `passa-cli listen` and leave it running. Note the pairing link it prints.

**(M)** `passa-cli devices --wait 5`. "Test PC" should be listed with its addresses.

Then repeat with each discovery method alone, by restarting `listen` and running `devices` with the same flag on both machines:

| Method | Flag | Found? | Time to find |
|---|---|---|---|
| mDNS + UDP | (none) | | |
| mDNS only | `--no-udp` | | |
| UDP only | `--no-mdns` | | |

Swap the roles (listen on the Mac, `devices` on Windows) and fill in the same table.

## 3. First transfer and the prompt

**(W)** `passa-cli listen`

**(M)** Send a few files and a folder by device name:

```sh
passa-cli send "Test PC" ~/Pictures/some-photo.jpg ~/Documents/some-folder
```

On Windows the offer is shown with the sender's name, short fingerprint, file count and size. Answer `y`. Both sides should show progress and then `Completed: N files`.

**(both)** Compare a file's hash on each side:

```sh
shasum -a 256 some-photo.jpg                     # (M)
Get-FileHash -Algorithm SHA256 some-photo.jpg    # (W, PowerShell)
```

Also try answering `n`: the sender should print `Declined: declined`.

## 4. Trust

**(M)** Send again. **(W)** At the prompt, answer `v`.

- Windows shows a 6-digit verification code and asks whether the other device shows the same code.
- The Mac prints `Test PC wants to verify this device. Verification code: ...`.

Check that the codes match, answer `y`, then `y` again to accept.

**(M)** Send once more. Windows should print `Accepted automatically (trusted device).` without asking. **(W)** `passa-cli trusted` lists the Mac as trusted.

Trust is one way: sending from Windows to the Mac still asks on the Mac.

**(W)** `passa-cli block "Test Mac"`, then send from the Mac: it should print `Declined: declined`, and Windows shows nothing. Undo with `passa-cli untrust "Test Mac"`.

## 5. Large files and many small files

Create test data on the sending machine:

```sh
# Mac: one 4 GB file of random data, and 5,000 small files
dd if=/dev/urandom of=big.bin bs=1m count=4096
mkdir small && for i in $(seq 1 5000); do head -c 2000 /dev/urandom > small/f$i.bin; done
```

```powershell
# Windows: a 4 GB file of random data, and 5,000 small files
$b = New-Object byte[] (64MB); $r = [Random]::new(); $f = [IO.File]::OpenWrite("$PWD\big.bin")
1..64 | % { $r.NextBytes($b); $f.Write($b, 0, $b.Length) }; $f.Close()
mkdir small; 1..5000 | % { $d = New-Object byte[] 2000; $r.NextBytes($d); [IO.File]::WriteAllBytes("$PWD\small\f$_.bin", $d) }
```

Send each one in both directions, over Wi-Fi and over Ethernet, and fill in the table. The speed is in the progress line. For the network's own speed, an `iperf3` run between the machines is the best reference. The goal is at least 80% of it (mission.md).

| Data | Direction | Network | Time | Speed | Network speed (iperf3) | Hashes match |
|---|---|---|---|---|---|---|
| 4 GB file | Mac → PC | Wi-Fi | | | | |
| 4 GB file | Mac → PC | Ethernet | | | | |
| 4 GB file | PC → Mac | Wi-Fi | | | | |
| 4 GB file | PC → Mac | Ethernet | | | | |
| 5,000 small files | Mac → PC | Wi-Fi | | | | |
| 5,000 small files | PC → Mac | Ethernet | | | | |

## 6. Interruptions

Check that no `.passapart` files are left in the receive folder after each of these:

| What | Expected |
|---|---|
| Ctrl+C on the sender during a large transfer | Receiver reports the transfer failed; no `.passapart` left |
| Ctrl+C on the receiver during a large transfer | Sender reports the transfer failed. The receiver's `.passapart` is deleted the next time `passa-cli` starts on that machine |
| Turn Wi-Fi off on one side during a transfer | Both report failure within about 30 s |
| Block UDP port 47470 in the receiver's firewall, then send | Sender: `the device didn't answer; a firewall may be blocking UDP connections` after about 5 s |

## 7. Report

Paste the filled-in tables, plus anything unexpected (error messages, slow discovery, prompts that didn't appear), into the conversation or an issue. Speeds below 80% of the network speed are expected at this stage: tuning is part of Milestone 11. Note them, though, because they show where to start.
