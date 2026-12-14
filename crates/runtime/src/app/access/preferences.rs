#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(in crate::app) use linux::start_watcher;

#[cfg(not(target_os = "linux"))]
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

impl Default for SystemPreferences {
    fn default() -> Self {
        let locale = std::env::var("GLUI_LOCALE")
            .ok()
            .filter(|tag| !tag.trim().is_empty())
            .or_else(sys_locale::get_locale)
            .map_or_else(|| "en".to_owned(), |value| normalize(&value));
        let mut prefs = Self {
            reduced_motion: false,
            high_contrast: platform_high_contrast(),
            accent: None,
            color_scheme: None,
            locale,
        };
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
        if let Some(value) = self.accent {
            prefs.accent = value;
        }
    }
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

#[cfg(target_os = "windows")]
fn platform_high_contrast() -> bool {
    use std::ffi::c_void;

    #[repr(C)]
    struct HighContrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, flags: u32) -> i32;
    }

    const SPI_GETHIGHCONTRAST: u32 = 0x0042;
    const HCF_HIGHCONTRASTON: u32 = 1;
    let mut contrast = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    // SAFETY: The structure and size match Win32 HIGHCONTRASTW. This read
    // does not consume the scheme string supplied by the OS.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.size,
            (&raw mut contrast).cast(),
            0,
        )
    };
    ok != 0 && contrast.flags & HCF_HIGHCONTRASTON != 0
}

#[cfg(not(target_os = "windows"))]
fn platform_high_contrast() -> bool {
    // GTK desktop high contrast theme names can include a ':dark' variant.
    std::env::var("GTK_THEME").is_ok_and(|theme| {
        theme.split(':').next().is_some_and(|name| {
            name.eq_ignore_ascii_case("HighContrast")
                || name.eq_ignore_ascii_case("HighContrastInverse")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
