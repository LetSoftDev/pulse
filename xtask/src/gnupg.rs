//! The GnuPG image for `cargo xtask test-integration` (ADR 0024): Pulse
//! must exchange encrypted mail with a program that is not Pulse.

use crate::greenmail::docker;

/// Pinned by digest, as GreenMail's image is. GnuPG comes from this Alpine
/// release's packages.
const DOCKERFILE: &str = "\
FROM alpine:3.25.1@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e
RUN apk add --no-cache gnupg
";

/// Builds the image and returns its name. Docker keeps it, so only the
/// first run downloads anything.
pub fn build_image() -> Result<String, String> {
    let folder = std::env::temp_dir().join(format!("pulse-gnupg-{}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|error| format!("cannot make a folder: {error}"))?;
    let result = build_in(&folder);
    let _ = std::fs::remove_dir_all(&folder);
    result
}

fn build_in(folder: &std::path::Path) -> Result<String, String> {
    std::fs::write(folder.join("Dockerfile"), DOCKERFILE)
        .map_err(|error| format!("cannot write the Dockerfile: {error}"))?;
    let folder = folder.to_str().ok_or("the temporary folder is not UTF-8")?;
    let name = "pulse-gnupg-test".to_owned();
    docker(&["build", "--quiet", "--tag", &name, folder])?;
    Ok(name)
}
