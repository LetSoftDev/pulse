//! `cargo xtask icon`: draws `apps/client/assets/icon/pulse.icns` and the menu
//! bar's `tray*.png` from the SVG files next to them, with `sips` and `iconutil`, which ship with
//! macOS. The result is committed, so only a change of the icon needs a
//! Mac; `bundle` just copies it.

use std::path::Path;

/// Below this many pixels the mark has a wider gap and a larger dot
/// (design Duo-3).
const SMALL_BELOW: u32 = 48;

/// The menu bar icons, without and with new mail, and their height in
/// pixels: macOS shows them 18 points high.
const TRAY: [&str; 2] = ["tray", "tray-unread"];
const TRAY_PIXELS: u32 = 36;

/// The images `iconutil` expects in an `.iconset` folder: their names and
/// their widths in pixels.
fn images() -> Vec<(String, u32)> {
    [16, 32, 128, 256, 512]
        .into_iter()
        .flat_map(|points| {
            [
                (format!("icon_{points}x{points}.png"), points),
                (format!("icon_{points}x{points}@2x.png"), points * 2),
            ]
        })
        .collect()
}

/// The drawing for an image `pixels` wide.
fn drawing(pixels: u32) -> &'static str {
    if pixels < SMALL_BELOW {
        "pulse-small.svg"
    } else {
        "pulse.svg"
    }
}

/// Draws every size and packs them into `pulse.icns`, then the menu bar
/// icons.
pub fn run() -> Result<(), String> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let folder = workspace.join("apps/client/assets/icon");
    let iconset = workspace.join("target/pulse.iconset");
    std::fs::create_dir_all(&iconset)
        .map_err(|error| format!("cannot create {}: {error}", iconset.display()))?;
    for (name, pixels) in images() {
        draw(&folder.join(drawing(pixels)), pixels, &iconset.join(name))?;
    }
    let icns = folder.join("pulse.icns");
    let args = ["-c", "icns", "-o", utf8(&icns)?, utf8(&iconset)?];
    crate::run("iconutil", &args)?;
    for name in TRAY {
        let svg = folder.join(format!("{name}.svg"));
        draw(&svg, TRAY_PIXELS, &folder.join(format!("{name}.png")))?;
    }
    Ok(())
}

/// Draws `svg` as a square of `pixels` into `png`.
fn draw(svg: &Path, pixels: u32, png: &Path) -> Result<(), String> {
    let size = pixels.to_string();
    let args = ["-s", "format", "png", "-z", &size, &size, utf8(svg)?];
    crate::run("sips", &[&args[..], &["--out", utf8(png)?]].concat())
}

fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_macos_asks_for_is_drawn() {
        let images = images();
        assert_eq!(images.len(), 10);
        assert!(images.contains(&("icon_16x16.png".into(), 16)));
        assert!(images.contains(&("icon_512x512@2x.png".into(), 1024)));
    }

    #[test]
    fn small_sizes_use_the_small_drawing() {
        assert_eq!(drawing(16), "pulse-small.svg");
        assert_eq!(drawing(32), "pulse-small.svg");
        assert_eq!(drawing(64), "pulse.svg");
    }
}
