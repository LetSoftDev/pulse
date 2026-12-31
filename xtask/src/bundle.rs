//! `cargo xtask bundle [--debug] [--no-sign]`: builds `pulse-client` and
//! wraps the binary in `target/bundle/Pulse.app`, ad-hoc signed with the
//! `codesign` that ships with macOS (plan decision U46).
//!
//! macOS shows notifications only for a process with a bundle identifier
//! (ADR 0010), so this is how real notifications can be tried. The
//! signature is ad hoc: the app runs on the Mac that built it; Developer
//! ID signing and notarization come later. This task never runs the app.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// The bundle identifier, for good: macOS ties notification permission,
/// keychain access and WebKit's data to it.
const BUNDLE_ID: &str = "dev.letsoft.pulse";

/// The client's binary name (`[[bin]] name` in `apps/client/Cargo.toml`).
const EXECUTABLE: &str = "pulse";

/// The icon's file name, in `apps/client/assets/icon/` (made by `cargo
/// xtask icon`) and in the bundle.
const ICON: &str = "pulse.icns";

/// Where the parts of `Pulse.app` go.
#[derive(Debug, PartialEq, Eq)]
pub struct BundlePaths {
    /// `<target>/bundle/Pulse.app`.
    pub app: PathBuf,
    /// `Pulse.app/Contents`.
    pub contents: PathBuf,
    /// `Contents/MacOS`, which holds the executable.
    pub macos: PathBuf,
    /// `Contents/Resources`, which holds the icon.
    pub resources: PathBuf,
    /// `Contents/Resources/pulse.icns`.
    pub icon: PathBuf,
    /// `Contents/Info.plist`.
    pub plist: PathBuf,
    /// `Contents/MacOS/pulse`.
    pub binary: PathBuf,
}

/// The layout of `Pulse.app` under the cargo `target` folder.
pub fn layout(target: &Path) -> BundlePaths {
    let app = target.join("bundle").join("Pulse.app");
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    BundlePaths {
        icon: resources.join(ICON),
        resources,
        plist: contents.join("Info.plist"),
        binary: macos.join(EXECUTABLE),
        macos,
        contents,
        app,
    }
}

/// Pulse opens `mailto:` links, once the user makes it the default for them
/// (ADR 0033).
const MAILTO: &str = concat!(
    "\t<key>CFBundleURLTypes</key><array><dict>",
    "<key>CFBundleURLName</key><string>Email address</string>",
    "<key>CFBundleTypeRole</key><string>Editor</string>",
    "<key>CFBundleURLSchemes</key><array><string>mailto</string></array>",
    "</dict></array>\n",
);

/// What macOS shows under its question whether Pulse may read the contacts. It
/// ends a program that asks without this text (ADR 0037).
const CONTACTS_USAGE: &str = "Pulse shows the names and photos of your contacts in place of \
     the names in mail. They stay on this Mac.";

/// The bundle's `Info.plist` for the given version (plan decision U46).
///
/// `LSFileQuarantineEnabled` is left out on purpose: it would quarantine
/// Pulse's database and logs too. The client tags the files it hands to
/// other apps itself (`apps/client/src/quarantine.rs`).
pub fn info_plist(version: &str) -> String {
    let strings = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleDisplayName", "Pulse"),
        ("CFBundleExecutable", EXECUTABLE),
        ("CFBundleIconFile", ICON),
        ("CFBundleIdentifier", BUNDLE_ID),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", "Pulse"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
        // WebKit's CSS `:has()`, which the stylesheet uses, needs 12.3.
        ("LSMinimumSystemVersion", "12.3"),
        (
            "LSApplicationCategoryType",
            "public.app-category.productivity",
        ),
        ("NSContactsUsageDescription", CONTACTS_USAGE),
    ];
    let mut plist = String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
        "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
        "<plist version=\"1.0\">\n<dict>\n",
    ));
    for (key, value) in strings {
        plist.push_str(&format!(
            "\t<key>{key}</key><string>{}</string>\n",
            xml_escape(value)
        ));
    }
    plist.push_str(MAILTO);
    plist.push_str("\t<key>NSHighResolutionCapable</key><true/>\n</dict>\n</plist>\n");
    plist
}

/// `text` with the five XML special characters escaped.
fn xml_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Builds `pulse-client`, writes `target/bundle/Pulse.app` and, with
/// `sign`, signs it ad hoc. Prints how to start it; never runs it.
pub fn run(release: bool, sign: bool) -> Result<(), String> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask has no parent folder")?;
    let target = workspace.join("target");
    if release {
        let env = build_without_local_paths(workspace)?;
        let env: Vec<(&str, &str)> = env.iter().map(|(name, value)| (*name, &**value)).collect();
        let build = ["build", "-p", "pulse-client", "--release"];
        crate::run_with_env("cargo", &build, &env)?;
    } else {
        crate::run("cargo", &["build", "-p", "pulse-client"])?;
    }

    let paths = layout(&target);
    remove_old_bundle(&target, &paths.app)?;
    for dir in [&paths.contents, &paths.macos, &paths.resources] {
        std::fs::create_dir_all(dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    }
    let profile = if release { "release" } else { "debug" };
    let built = target.join(profile).join(EXECUTABLE);
    std::fs::copy(&built, &paths.binary)
        .map_err(|error| format!("cannot copy {}: {error}", built.display()))?;
    make_executable(&paths.binary)?;
    let icon = workspace.join("apps/client/assets/icon").join(ICON);
    std::fs::copy(&icon, &paths.icon)
        .map_err(|error| format!("cannot copy {}: {error}", icon.display()))?;
    // xtask inherits the workspace version, as `pulse-client` does (a test
    // checks the client's manifest).
    std::fs::write(&paths.plist, info_plist(env!("CARGO_PKG_VERSION")))
        .map_err(|error| format!("cannot write {}: {error}", paths.plist.display()))?;

    if sign {
        sign_ad_hoc(&paths.app)?;
    } else {
        eprintln!("--no-sign: the bundle is not signed");
    }
    println!("built {}", paths.app.display());
    println!("start it with: open target/bundle/Pulse.app");
    Ok(())
}

/// The environment of a release build whose binary does not name this
/// Mac's folders: panic messages and C assertions hold source paths, and
/// those hold the name of the user who built it.
fn build_without_local_paths(workspace: &Path) -> Result<[(&'static str, String); 3], String> {
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".cargo")))
        .ok_or("neither CARGO_HOME nor the home folder is known")?;
    let utf8 = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or("a path is not UTF-8")
    };
    let (cargo_home, workspace) = (utf8(&cargo_home)?, utf8(workspace)?);
    // The unit separator, so that a folder name may hold a space.
    let rust = format!(
        "--remap-path-prefix={cargo_home}=/cargo\u{1f}--remap-path-prefix={workspace}=/pulse"
    );
    let c =
        format!("-ffile-prefix-map='{cargo_home}'=/cargo -ffile-prefix-map='{workspace}'=/pulse");
    Ok([
        ("CARGO_ENCODED_RUSTFLAGS", rust),
        ("CFLAGS", c),
        // The `cc` crate then splits CFLAGS as a shell does.
        ("CC_SHELL_ESCAPED_FLAGS", "1".into()),
    ])
}

/// Removes an old bundle at `app`, refusing anything that is not inside
/// `<target>/bundle` (so a wrong path never deletes a folder elsewhere).
/// A link there is removed itself, never followed.
fn remove_old_bundle(target: &Path, app: &Path) -> Result<(), String> {
    let inside = app.strip_prefix(target.join("bundle")).is_ok_and(|rest| {
        rest.components().next().is_some()
            && rest
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
    });
    if !inside {
        return Err(format!(
            "refusing to remove {}: it is not inside {}",
            app.display(),
            target.join("bundle").display()
        ));
    }
    let removed = match std::fs::symlink_metadata(app) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(app),
        Ok(_) => std::fs::remove_file(app),
    };
    removed.map_err(|error| format!("cannot remove {}: {error}", app.display()))
}

/// Sets the copied binary to `rwxr-xr-x`.
#[cfg(unix)]
fn make_executable(binary: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(binary, std::fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("cannot make {} executable: {error}", binary.display()))
}

/// Unix permissions do not exist here; an app bundle is a macOS thing.
#[cfg(not(unix))]
fn make_executable(_binary: &Path) -> Result<(), String> {
    Ok(())
}

/// Signs `app` ad hoc with `codesign`, or says why it was skipped when
/// `codesign` is not installed.
fn sign_ad_hoc(app: &Path) -> Result<(), String> {
    let app = app.to_str().ok_or("the bundle path is not UTF-8")?;
    let args = ["--force", "-s", "-", "--timestamp=none", app];
    eprintln!("$ codesign {}", args.join(" "));
    match Command::new("codesign").args(args).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err("`codesign` failed".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            eprintln!("codesign is not installed: the bundle is not signed");
            Ok(())
        }
        Err(error) => Err(format!("cannot start `codesign`: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plist_has_the_bundle_keys() {
        let plist = info_plist("1.2.3");
        let strings = [
            ("CFBundleDevelopmentRegion", "en"),
            ("CFBundleDisplayName", "Pulse"),
            ("CFBundleName", "Pulse"),
            ("CFBundleExecutable", "pulse"),
            ("CFBundleIconFile", "pulse.icns"),
            ("CFBundleIdentifier", "dev.letsoft.pulse"),
            ("CFBundleInfoDictionaryVersion", "6.0"),
            ("CFBundlePackageType", "APPL"),
            ("CFBundleShortVersionString", "1.2.3"),
            ("CFBundleVersion", "1.2.3"),
            ("LSMinimumSystemVersion", "12.3"),
            (
                "LSApplicationCategoryType",
                "public.app-category.productivity",
            ),
            ("NSContactsUsageDescription", CONTACTS_USAGE),
        ];
        for (key, value) in strings {
            let entry = format!("<key>{key}</key><string>{value}</string>");
            assert!(plist.contains(&entry), "{entry} missing in:\n{plist}");
        }
        assert!(plist.contains("<key>NSHighResolutionCapable</key><true/>"));
        assert!(plist.contains("<array><string>mailto</string></array>"));
        assert!(plist.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(plist.trim_end().ends_with("</plist>"));
        // It would quarantine the database and logs too; the client tags
        // the files it hands out instead (plan, review round 2).
        assert!(!plist.contains("LSFileQuarantineEnabled"));
    }

    #[test]
    fn the_plist_escapes_values() {
        let plist = info_plist("1.0<&>\"'");
        assert!(
            plist.contains("<string>1.0&lt;&amp;&gt;&quot;&apos;</string>"),
            "{plist}"
        );
        assert!(!plist.contains("1.0<&>"));
    }

    #[test]
    fn the_layout_is_a_mac_app() {
        let paths = layout(Path::new("/work/target"));
        let app = PathBuf::from("/work/target/bundle/Pulse.app");
        assert_eq!(
            paths,
            BundlePaths {
                contents: app.join("Contents"),
                macos: app.join("Contents/MacOS"),
                resources: app.join("Contents/Resources"),
                icon: app.join("Contents/Resources/pulse.icns"),
                plist: app.join("Contents/Info.plist"),
                binary: app.join("Contents/MacOS/pulse"),
                app,
            }
        );
    }

    #[test]
    fn the_client_binary_is_named_pulse_and_takes_the_workspace_version() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/client/Cargo.toml");
        let text = std::fs::read_to_string(manifest).expect("the client's manifest is readable");
        // `run` copies `target/<profile>/pulse` and stamps xtask's own
        // version, which is the workspace's.
        assert!(text.contains("[[bin]]\nname = \"pulse\""), "{text}");
        assert!(text.contains("version.workspace = true"), "{text}");
    }

    #[test]
    fn an_old_bundle_outside_target_is_never_removed() {
        let root = std::env::temp_dir().join(format!("xtask-bundle-test-{}", std::process::id()));
        let target = root.join("target");
        let outside = root.join("elsewhere/Pulse.app");
        let inside = target.join("bundle/Pulse.app");
        for dir in [&outside, &inside] {
            std::fs::create_dir_all(dir.join("Contents")).expect("a test folder");
        }

        let refused = [
            outside.clone(),
            target.join("bundle"),
            target.join("bundle/../Pulse.app"),
            target.join("bundle/../../elsewhere/Pulse.app"),
            PathBuf::from("bundle/Pulse.app"),
        ];
        for app in &refused {
            assert!(remove_old_bundle(&target, app).is_err(), "{app:?}");
        }
        assert!(outside.join("Contents").is_dir());

        remove_old_bundle(&target, &inside).expect("the old bundle is removed");
        assert!(!inside.exists());
        remove_old_bundle(&target, &inside).expect("a missing bundle is fine");

        std::fs::remove_dir_all(&root).expect("the test folder is removed");
    }
}
