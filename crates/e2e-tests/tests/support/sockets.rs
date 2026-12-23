//! Which peers this process has sockets to, watched while a test runs
//! (spec AC-02).

use std::collections::BTreeSet;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

/// Looks at the process's sockets many times a second until
/// [`Self::peers`]. A connection has to outlive a look to be seen: enough
/// for TLS to a server on the internet, so together with
/// `network_boundary.rs` a new destination does not go unnoticed.
pub struct SocketWatch {
    stop: Arc<AtomicBool>,
    looks: JoinHandle<BTreeSet<String>>,
}

impl SocketWatch {
    /// `None` where `lsof` is not part of the system.
    pub fn start() -> Option<Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let looks = std::thread::spawn(move || {
            let mut peers = BTreeSet::new();
            while !stopped.load(Ordering::Relaxed) {
                peers.extend(look());
                std::thread::sleep(Duration::from_millis(20));
            }
            peers
        });
        Some(Self { stop, looks })
    }

    /// Stops, and returns every `address:port` seen.
    pub fn peers(self) -> BTreeSet<String> {
        self.stop.store(true, Ordering::Relaxed);
        self.looks.join().unwrap()
    }
}

fn look() -> Vec<String> {
    let process = std::process::id().to_string();
    let output = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &process, "-i", "-Fn"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| Some(line.split_once("->")?.1.to_owned()))
        .collect()
}
