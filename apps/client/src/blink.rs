//! The dot of the menu bar icon fades and comes back while there are new
//! messages, then rests. Without any no timer runs.

use std::f32::consts::PI;
use std::time::Duration;

use anyhow::{Result, ensure};
use dioxus_desktop::trayicon::Icon;
use tokio::sync::watch::Receiver;

/// How often the dot changes each time it fades and comes back.
const STEPS: usize = 32;
const STEP: Duration = Duration::from_millis(50);
/// The full dot in between. It also halves what the drawing costs.
const REST: Duration = Duration::from_secs(2);
/// What is left of the dot at its faintest: a glance must not miss it.
const FAINTEST: f32 = 0.2;

/// Calls `show` with the frame of [`frames`] to show, for as long as there is
/// `new_mail`.
pub async fn blink(mut new_mail: Receiver<bool>, show: impl Fn(usize)) {
    while new_mail.wait_for(|new| *new).await.is_ok() {
        for step in 1..=STEPS {
            show(step.min(STEPS - step));
            tokio::time::sleep(STEP).await;
        }
        tokio::time::sleep(REST).await;
    }
}

/// The icon from its full dot to its faintest, given the PNG files without the
/// dot and with it.
pub fn frames(without: &[u8], with: &[u8]) -> Result<Vec<Icon>> {
    let (without, with) = (Pixels::read(without)?, Pixels::read(with)?);
    ensure!(without.size == with.size, "the icons differ in size");
    let (width, height) = with.size;
    let icon = |frame| {
        let pixels = mix(&without.rgba, &with.rgba, strength(frame));
        Ok(Icon::from_rgba(pixels, width, height)?)
    };
    (0..=STEPS / 2).map(icon).collect()
}

/// How much of the dot there is: slow at both ends, like a breath.
fn strength(frame: usize) -> f32 {
    let done = frame as f32 / (STEPS / 2) as f32;
    let wave = f32::midpoint(1.0, (PI * done).cos());
    FAINTEST + (1.0 - FAINTEST) * wave
}

/// `from` for 0, `to` for 1.
fn mix(from: &[u8], to: &[u8], share: f32) -> Vec<u8> {
    let byte = |(from, to): (&u8, &u8)| {
        let (from, to) = (f32::from(*from), f32::from(*to));
        (from + (to - from) * share).round() as u8
    };
    from.iter().zip(to).map(byte).collect()
}

struct Pixels {
    rgba: Vec<u8>,
    size: (u32, u32),
}

impl Pixels {
    fn read(png: &[u8]) -> Result<Self> {
        let mut reader = png::Decoder::new(png).read_info()?;
        let mut rgba = vec![0; reader.output_buffer_size()];
        let read = reader.next_frame(&mut rgba)?;
        ensure!(
            read.color_type == png::ColorType::Rgba,
            "the icon has no RGBA"
        );
        Ok(Self {
            rgba,
            size: (read.width, read.height),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use tokio::sync::watch;
    use tokio::time::{Instant, timeout};

    use super::*;

    #[test]
    fn the_dot_fades_but_never_goes() {
        let strengths: Vec<f32> = (0..=STEPS / 2).map(strength).collect();
        assert!((strengths[0] - 1.0).abs() < 0.001);
        assert!((strengths[STEPS / 2] - FAINTEST).abs() < 0.001);
        // Never a jump the eye could see.
        assert!(
            strengths
                .windows(2)
                .all(|two| (0.0..0.1).contains(&(two[0] - two[1])))
        );
    }

    #[test]
    fn pixels_are_mixed() {
        assert_eq!(mix(&[0, 200, 255], &[100, 0, 255], 0.0), [0, 200, 255]);
        assert_eq!(mix(&[0, 200, 255], &[100, 0, 255], 0.5), [50, 100, 255]);
        assert_eq!(mix(&[0, 200, 255], &[100, 0, 255], 1.0), [100, 0, 255]);
    }

    #[tokio::test(start_paused = true)]
    async fn it_blinks_only_while_there_is_new_mail() {
        let (new_mail, wait) = watch::channel(false);
        let shown = RefCell::new(Vec::new());
        let start = Instant::now();
        let blinking = blink(wait, |frame| shown.borrow_mut().push(frame));
        tokio::pin!(blinking);

        let hour = Duration::from_secs(3600);
        assert!(timeout(hour, &mut blinking).await.is_err());
        assert!(shown.borrow().is_empty());

        new_mail.send_replace(true);
        let once = STEP * 32 + REST / 2;
        assert!(timeout(once, &mut blinking).await.is_err());
        let frames = shown.take();
        assert_eq!(frames.len(), STEPS);
        assert_eq!((frames[0], frames[15], frames[31]), (1, 16, 0));

        new_mail.send_replace(false);
        assert!(timeout(hour, &mut blinking).await.is_err());
        assert!(shown.borrow().is_empty());

        drop(new_mail);
        blinking.await;
        assert!(start.elapsed() > hour * 2);
    }
}
