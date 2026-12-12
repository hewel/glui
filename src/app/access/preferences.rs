use std::sync::LazyLock;

static LOCALE: LazyLock<String> = LazyLock::new(|| {
    std::env::var("GLEAM_UI_LOCALE")
        .ok()
        .filter(|tag| !tag.trim().is_empty())
        .or_else(sys_locale::get_locale)
        .map_or_else(|| "en".to_owned(), |value| normalize(&value))
});

pub(in crate::app) fn system_locale() -> &'static str {
    &LOCALE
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

static HIGH_CONTRAST: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("GLEAM_UI_HIGH_CONTRAST")
        .ok()
        .and_then(|setting| match setting.to_ascii_lowercase().as_str() {
            "1" | "true" | "high" => Some(true),
            "0" | "false" | "normal" => Some(false),
            _ => None,
        })
        .unwrap_or_else(platform_high_contrast)
});

pub(in crate::app) fn system_high_contrast() -> bool {
    *HIGH_CONTRAST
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
    fn explicit_script_overrides_locale_language_direction() {
        assert!(is_rtl("ar_EG.UTF-8"));
        assert!(!is_rtl("ar-Latn-EG"));
        assert!(is_rtl("az-Arab-IR"));
        assert!(!is_rtl("zh-Hant-TW"));
        assert_eq!(normalize("ar_EG.UTF-8@currency"), "ar-eg");
        assert_eq!(normalize("C.UTF-8"), "en");
    }
}
