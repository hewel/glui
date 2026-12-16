#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(in crate::app) use linux::start_watcher;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::platform_preferences;
#[cfg(target_os = "macos")]
pub(in crate::app) use macos::start_watcher;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows::platform_preferences;
#[cfg(target_os = "windows")]
pub(in crate::app) use windows::start_watcher;

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub(in crate::app) fn start_watcher(
    _: SystemPreferences,
    _: impl Fn(SystemPreferences) + Send + 'static,
) -> Option<std::convert::Infallible> {
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct SystemPreferences {
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub accent: Option<u32>,
    pub color_scheme: Option<bool>,
    pub locale: String,
}

#[cfg(target_arch = "wasm32")]
impl Default for SystemPreferences {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            high_contrast: false,
            accent: None,
            color_scheme: None,
            locale: "en".into(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for SystemPreferences {
    fn default() -> Self {
        let locale = std::env::var("GLUI_LOCALE")
            .ok()
            .filter(|tag| !tag.trim().is_empty())
            .or_else(sys_locale::get_locale)
            .map_or_else(|| "en".to_owned(), |value| normalize(&value));
        let mut prefs = platform_preferences(locale);
        EnvOverrides::read().apply(&mut prefs);
        prefs
    }
}

struct EnvOverrides {
    motion: Option<bool>,
    contrast: Option<bool>,
    // Outer None means unspecified; Some(None) explicitly disables the accent.
    accent: Option<Option<u32>>,
}

impl EnvOverrides {
    fn read() -> Self {
        Self::parse(|key| std::env::var(key).ok())
    }

    fn parse(get: impl Fn(&str) -> Option<String>) -> Self {
        let flag = |key, yes: &str, no: &str| {
            let value = get(key)?;
            match value.to_ascii_lowercase().as_str() {
                "1" | "true" => Some(true),
                "0" | "false" => Some(false),
                s if s == yes => Some(true),
                s if s == no => Some(false),
                _ => None,
            }
        };
        Self {
            motion: flag("GLUI_REDUCED_MOTION", "reduced", "full"),
            contrast: flag("GLUI_HIGH_CONTRAST", "high", "normal"),
            accent: get("GLUI_ACCENT").as_deref().and_then(parse_accent),
        }
    }

    fn apply(&self, prefs: &mut SystemPreferences) {
        if let Some(value) = self.motion {
            prefs.reduced_motion = value;
        }
        if let Some(value) = self.contrast {
            prefs.high_contrast = value;
        }
        // High contrast uses the theme's accessible accent, never an unverified
        // OS color. Only explicit GLUI_ACCENT (including "off") takes precedence.
        if let Some(value) = self.accent {
            prefs.accent = value;
        } else if prefs.high_contrast {
            prefs.accent = None;
        }
    }
}

struct PreferenceTracker {
    env: EnvOverrides,
    last_emitted: SystemPreferences,
}

impl PreferenceTracker {
    fn new(initial: SystemPreferences) -> Self {
        Self {
            env: EnvOverrides::read(),
            last_emitted: initial,
        }
    }

    // Always start from raw OS values so disabling contrast restores the latest accent.
    fn update(&mut self, mut next: SystemPreferences) -> Option<SystemPreferences> {
        self.env.apply(&mut next);
        if next == self.last_emitted {
            return None;
        }
        self.last_emitted.clone_from(&next);
        Some(next)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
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

fn parse_accent(value: &str) -> Option<Option<u32>> {
    if value.eq_ignore_ascii_case("none") || value.eq_ignore_ascii_case("off") {
        return Some(None);
    }
    let hex = value.strip_prefix('#').unwrap_or(value);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(Some)
}

fn normalize(value: &str) -> String {
    let tag = value.trim().split(['.', '@', ':']).next().unwrap_or("");
    if tag.is_empty()
        || ["c", "posix", "und"]
            .iter()
            .any(|v| tag.eq_ignore_ascii_case(v))
    {
        return "en".into();
    }
    tag.replace('_', "-").to_ascii_lowercase()
}

pub(in crate::app) fn is_rtl(locale: &str) -> bool {
    let mut subtags = locale.split(['-', '_', '.', '@']);
    let language = subtags.next().unwrap_or("");
    if let Some(script) = subtags
        .next()
        .filter(|tag| tag.len() == 4 && tag.bytes().all(|ch| ch.is_ascii_alphabetic()))
    {
        return ["arab", "hebr", "thaa", "nkoo", "adlm", "syrc"]
            .iter()
            .any(|value| script.eq_ignore_ascii_case(value));
    }
    [
        "ar", "fa", "he", "iw", "ur", "ps", "dv", "yi", "ckb", "sd", "ug",
    ]
    .iter()
    .any(|value| language.eq_ignore_ascii_case(value))
}

#[cfg(any(target_os = "windows", test))]
fn windows_preferences(
    locale: String,
    contrast_flags: Option<u32>,
    animations: Option<i32>,
    argb: Option<u32>,
) -> SystemPreferences {
    const HCF_HIGHCONTRASTON: u32 = 1;
    SystemPreferences {
        high_contrast: contrast_flags.is_some_and(|flags| flags & HCF_HIGHCONTRASTON != 0),
        reduced_motion: animations == Some(0),
        // DWM returns AARRGGBB, not the registry AccentColor's AABBGGRR.
        accent: argb.map(|color| color & 0x00ff_ffff),
        color_scheme: None,
        locale,
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "windows", target_os = "macos")))]
fn platform_preferences(locale: String) -> SystemPreferences {
    // GTK desktop high contrast theme names can include a ':dark' variant.
    let high_contrast = std::env::var("GTK_THEME").is_ok_and(|theme| {
        theme.split(':').next().is_some_and(|name| {
            name.eq_ignore_ascii_case("HighContrast")
                || name.eq_ignore_ascii_case("HighContrastInverse")
        })
    });
    SystemPreferences {
        high_contrast,
        reduced_motion: false,
        accent: None,
        color_scheme: None,
        locale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_channels_are_srgb_and_must_be_in_range() {
        assert_eq!(rgb((0., 0.5, 1.)), Some(0x0080ff));
        assert_eq!(rgb((1., 0., 0.)), Some(0xff0000));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01, 1.01] {
            assert_eq!(rgb((0., bad, 1.)), None);
        }
    }

    #[test]
    fn windows_decodes_dwm_rgb_and_spi_results() {
        let prefs = windows_preferences("en".into(), Some(0x81), Some(0), Some(0xa012_34ef));
        assert!(prefs.high_contrast && prefs.reduced_motion);
        assert_eq!(prefs.accent, Some(0x1234ef));
        for enabled in [None, Some(1), Some(-1)] {
            let prefs = windows_preferences("en".into(), Some(0x80), enabled, None);
            assert!(!prefs.high_contrast && !prefs.reduced_motion);
            assert_eq!(prefs.accent, None);
        }
    }

    #[test]
    fn tracker_suppresses_only_os_accents_and_restores_the_latest_color() {
        let mut os = windows_preferences("en".into(), None, None, Some(0x123456));
        let mut tracker = PreferenceTracker {
            env: EnvOverrides::parse(|_| None),
            last_emitted: os.clone(),
        };
        assert_eq!(tracker.update(os.clone()), None);
        os.high_contrast = true;
        let high = tracker.update(os.clone()).unwrap();
        assert!(high.high_contrast);
        assert_eq!(high.accent, None);
        os.accent = Some(0xabcdef);
        assert_eq!(tracker.update(os.clone()), None);
        os.high_contrast = false;
        assert_eq!(tracker.update(os.clone()), Some(os.clone()));

        tracker.env = EnvOverrides::parse(|key| (key == "GLUI_ACCENT").then(|| "#235f50".into()));
        os.high_contrast = true;
        assert_eq!(tracker.update(os.clone()).unwrap().accent, Some(0x235f50));
        os.accent = None;
        assert_eq!(tracker.update(os), None);
    }

    #[test]
    fn overrides_survive_live_updates() {
        for (motion, contrast, accent, enabled, rgb) in [
            ("reduced", "high", "#235f50", true, Some(0x235f50)),
            ("true", "1", "abcdef", true, Some(0xabcdef)),
            ("1", "true", "000000", true, Some(0)),
            ("full", "normal", "none", false, None),
            ("false", "0", "off", false, None),
            ("0", "false", "FFFFFF", false, Some(0xffffff)),
        ] {
            let env = EnvOverrides::parse(|key| {
                Some(
                    match key {
                        "GLUI_REDUCED_MOTION" => motion,
                        "GLUI_HIGH_CONTRAST" => contrast,
                        "GLUI_ACCENT" => accent,
                        _ => unreachable!(),
                    }
                    .into(),
                )
            });
            for os in [true, false] {
                let mut prefs = SystemPreferences {
                    high_contrast: os,
                    reduced_motion: os,
                    accent: Some(1),
                    color_scheme: None,
                    locale: "en".into(),
                };
                env.apply(&mut prefs);
                assert_eq!(
                    (prefs.reduced_motion, prefs.high_contrast, prefs.accent),
                    (enabled, enabled, rgb)
                );
            }
        }
        for invalid in ["", "#fff", "+12345", " 123456", "1234567", "#ffgg00"] {
            assert_eq!(parse_accent(invalid), None);
        }
    }

    #[test]
    fn explicit_script_overrides_locale_language_direction() {
        assert!(is_rtl("ar_EG.UTF-8"));
        assert!(!is_rtl("ar-Latn-EG"));
        assert!(is_rtl("az-Arab-IR"));
        assert!(!is_rtl("zh-Hant-TW"));
        assert_eq!(normalize("ar_EG.UTF-8@currency"), "ar-eg");
        assert_eq!(normalize("C.UTF-8"), "en");
    }
}
