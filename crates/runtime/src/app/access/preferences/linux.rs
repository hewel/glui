use ashpd::{desktop::settings::Settings, zvariant::OwnedValue};
use futures_lite::{StreamExt, future};

use super::{EnvOverrides, SystemPreferences};

const APPEARANCE: &str = "org.freedesktop.appearance";
const GNOME: &str = "org.gnome.desktop.interface";

pub(in crate::app) struct Watcher {
    stop: async_channel::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(in crate::app) fn start_watcher(
    initial: SystemPreferences,
    emit: impl Fn(SystemPreferences) + Send + 'static,
) -> Option<Watcher> {
    let (stop, canceled) = async_channel::bounded(1);
    let thread = std::thread::Builder::new()
        .name("glui-preferences".into())
        .spawn(move || {
            // Cancellation covers connection and initial reads, not just the signal loop.
            future::block_on(future::race(watch(initial, emit), async {
                let _ = canceled.recv().await;
            }));
        })
        .ok()?;
    Some(Watcher {
        stop,
        thread: Some(thread),
    })
}

async fn watch(mut current: SystemPreferences, emit: impl Fn(SystemPreferences)) {
    let Ok(settings) = Settings::new().await else {
        return;
    };
    // Subscribe first so changes during the reads aren't lost.
    let mut changes = settings.receive_setting_changed().await.ok();
    let env = EnvOverrides::read();
    let fallback = current.high_contrast;
    let mut portal = Portal {
        scheme: settings.read(APPEARANCE, "color-scheme").await.ok(),
        contrast: settings.read(APPEARANCE, "contrast").await.ok(),
        accent: settings.read(APPEARANCE, "accent-color").await.ok(),
        motion: settings.read(APPEARANCE, "reduced-motion").await.ok(),
        animations: settings.read(GNOME, "enable-animations").await.ok(),
    };
    loop {
        let next = portal.effective(&current.locale, fallback, &env);
        if next != current {
            current = next;
            emit(current.clone());
        }
        let Some(stream) = changes.as_mut() else {
            return;
        };
        loop {
            let Some(change) = stream.next().await else {
                return;
            };
            if portal.update(change.namespace(), change.key(), change.value()) {
                break;
            }
        }
    }
}

#[derive(Default)]
struct Portal {
    scheme: Option<u32>,
    contrast: Option<u32>,
    accent: Option<(f64, f64, f64)>,
    motion: Option<u32>,
    animations: Option<bool>,
}

impl Portal {
    fn update(&mut self, namespace: &str, key: &str, value: &OwnedValue) -> bool {
        match (namespace, key) {
            (APPEARANCE, "color-scheme") => self.scheme = value.try_into().ok(),
            (APPEARANCE, "contrast") => self.contrast = value.try_into().ok(),
            (APPEARANCE, "accent-color") => {
                self.accent = value.try_clone().ok().and_then(|v| v.try_into().ok());
            }
            (APPEARANCE, "reduced-motion") => self.motion = value.try_into().ok(),
            (GNOME, "enable-animations") => self.animations = value.try_into().ok(),
            _ => return false,
        }
        true
    }

    fn effective(&self, locale: &str, fallback: bool, env: &EnvOverrides) -> SystemPreferences {
        let mut prefs = SystemPreferences {
            color_scheme: match self.scheme {
                Some(1) => Some(true),
                Some(2) => Some(false),
                _ => None,
            },
            high_contrast: self.contrast.and_then(flag).unwrap_or(fallback),
            reduced_motion: self
                .motion
                .and_then(flag)
                .unwrap_or(self.animations == Some(false)),
            accent: self.accent.and_then(rgb),
            locale: locale.into(),
        };
        env.apply(&mut prefs);
        prefs
    }
}

fn flag(value: u32) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn rgb((r, g, b): (f64, f64, f64)) -> Option<u32> {
    let mut color = 0;
    for channel in [r, g, b] {
        if !(0.0..=1.0).contains(&channel) {
            return None;
        }
        color = (color << 8) | (channel * 255.).round() as u32;
    }
    Some(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_keys_and_motion_fallback() {
        let env = EnvOverrides::parse(|_| None);
        let mut portal = Portal::default();
        for (value, scheme) in [(0u32, None), (1, Some(true)), (2, Some(false)), (3, None)] {
            portal.update(APPEARANCE, "color-scheme", &value.into());
            assert_eq!(portal.effective("en", false, &env).color_scheme, scheme);
        }
        for (value, expected) in [(0u32, Some(false)), (1, Some(true)), (2, None)] {
            portal.update(APPEARANCE, "contrast", &value.into());
            for fallback in [true, false] {
                let prefs = portal.effective("en", fallback, &env);
                assert_eq!(prefs.high_contrast, expected.unwrap_or(fallback));
                assert_eq!(prefs.accent, None);
            }
        }
        for animations in [false, true] {
            portal.update(GNOME, "enable-animations", &animations.into());
            for motion in [None, Some(0), Some(1), Some(3)] {
                portal.motion = motion;
                assert_eq!(
                    portal.effective("en", false, &env).reduced_motion,
                    match motion {
                        Some(0) => false,
                        Some(1) => true,
                        _ => !animations,
                    }
                );
            }
        }
    }

    #[test]
    fn accent_channels_are_srgb_and_must_be_in_range() {
        assert_eq!(rgb((0., 0.5, 1.)), Some(0x0080ff));
        assert_eq!(rgb((1., 0., 0.)), Some(0xff0000));
        for bad in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert_eq!(rgb((0., bad, 1.)), None);
        }
    }
}
