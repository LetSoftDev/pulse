//! A throwaway GreenMail container for `cargo xtask test-integration`
//! (ADR 0007). Std only: contributors need nothing but Docker.

use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::process::Command;
use std::time::{Duration, Instant};

/// Pinned by digest (the multi-arch index): a tag can be moved, a digest
/// cannot. Update both together, after reading GreenMail's changelog.
pub const IMAGE: &str = "greenmail/standalone:2.1.18@sha256:11ba29c211422f2fcceeec22b963fa7cec888a6737a754bfefaf45ea5098a73a";

/// The image's default options, plus the test users, with authentication
/// on (the default `-Dgreenmail.auth.disabled` would accept any password).
const OPTIONS: &str = "-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 \
    -Dgreenmail.tls.keystore.file=/home/greenmail/greenmail.p12 \
    -Dgreenmail.tls.keystore.password=changeit \
    -Dgreenmail.users=anna:anna-pw@pulse.example,ben:ben-pw@pulse.example \
    -Dgreenmail.users.login=email";

/// The container ports and the variables the tests read them from.
const PORTS: [(u16, &str); 4] = [
    (3025, "PULSE_GREENMAIL_SMTP"),
    (3465, "PULSE_GREENMAIL_SMTPS"),
    (3143, "PULSE_GREENMAIL_IMAP"),
    (3993, "PULSE_GREENMAIL_IMAPS"),
];

/// A running container; removed when dropped, also on failure or panic.
pub struct GreenMail {
    name: String,
    /// `(variable, value)` pairs for the test process.
    pub env: Vec<(String, String)>,
}

impl GreenMail {
    /// Starts the container with each port published on a random
    /// `127.0.0.1` port, and waits until IMAP greets.
    pub fn start() -> Result<Self, String> {
        docker(&["version", "--format", "{{.Server.Version}}"]).map_err(|_| {
            "Docker is required for integration tests (is it installed and running?)".to_owned()
        })?;
        let name = format!("pulse-greenmail-{}", std::process::id());
        let mut args = vec![
            "run".to_owned(),
            "--detach".into(),
            "--rm".into(),
            "--name".into(),
            name.clone(),
        ];
        // A cap, so the JVM sizes its heap for the container, not the host.
        args.extend(["--memory".into(), "768m".into()]);
        args.extend(["--env".into(), format!("GREENMAIL_OPTS={OPTIONS}")]);
        for (port, _) in PORTS {
            args.extend(["--publish".into(), format!("127.0.0.1::{port}")]);
        }
        args.push(IMAGE.into());
        docker(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
        // From here on, Drop removes the container.
        let mut greenmail = Self {
            name,
            env: vec![("PULSE_GREENMAIL_HOST".into(), "127.0.0.1".into())],
        };
        for (port, variable) in PORTS {
            let published = docker(&["port", &greenmail.name, &format!("{port}/tcp")])?;
            let host_port = parse_published_port(&published).ok_or_else(|| {
                format!("cannot read the published port of {port}: {published:?}")
            })?;
            greenmail.env.push((variable.into(), host_port.to_string()));
        }
        greenmail.wait_until_ready(Duration::from_secs(90))?;
        Ok(greenmail)
    }

    fn port(&self, variable: &str) -> Option<u16> {
        self.env
            .iter()
            .find(|(name, _)| name == variable)
            .and_then(|(_, value)| value.parse().ok())
    }

    /// GreenMail is ready when plain IMAP sends its `* OK` greeting.
    fn wait_until_ready(&self, limit: Duration) -> Result<(), String> {
        let port = self.port("PULSE_GREENMAIL_IMAP").ok_or("no IMAP port")?;
        let started = Instant::now();
        while started.elapsed() < limit {
            if greets(port) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err(format!(
            "GreenMail did not start within {} s",
            limit.as_secs()
        ))
    }
}

impl Drop for GreenMail {
    fn drop(&mut self) {
        let _ = docker(&["rm", "--force", &self.name]);
    }
}

fn greets(port: u16) -> bool {
    let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).is_ok() && line.starts_with("* OK")
}

/// Runs `docker` and returns its standard output.
pub fn docker(args: &[&str]) -> Result<String, String> {
    let output = Command::new("docker")
        .args(args)
        .output()
        .map_err(|error| format!("cannot run docker: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "`docker {}` failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// The host port in `docker port` output (`127.0.0.1:49153`, one line per
/// address family).
fn parse_published_port(output: &str) -> Option<u16> {
    output
        .lines()
        .find_map(|line| line.trim().rsplit_once(':')?.1.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_published_port() {
        assert_eq!(parse_published_port("127.0.0.1:49153\n"), Some(49153));
        assert_eq!(
            parse_published_port("[::1]:49154\n127.0.0.1:49153\n"),
            Some(49154)
        );
        assert_eq!(parse_published_port(""), None);
    }

    #[test]
    fn the_image_is_pinned_by_digest() {
        assert!(IMAGE.contains("@sha256:"));
    }
}
