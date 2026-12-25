//! Share immutable CSL tables. Sorting and range expansion modify only a
//! request-local copy of the selected style.
use super::Result;
use hayagriva::citationberg::{IndependentStyle, Locale, Style};
use std::{borrow::Cow, sync::LazyLock};

type Tables = (Cow<'static, IndependentStyle>, &'static [Locale]);

#[cfg(not(feature = "full-archive"))]
pub(super) fn load(name: &str) -> Result<Tables> {
    // The two native styles both use en-US when no locale is requested.
    // Entry languages still control title casing independently.
    static EN: LazyLock<[Locale; 1]> = LazyLock::new(|| {
        [
            ciborium::from_reader(&include_bytes!("../assets/en-US.cbor")[..])
                .expect("bundled US English CSL locale"),
        ]
    });
    static IEEE: LazyLock<Style> = LazyLock::new(|| {
        ciborium::from_reader(&include_bytes!("../assets/ieee.cbor")[..])
            .expect("bundled IEEE style")
    });
    static APA: LazyLock<Style> = LazyLock::new(|| {
        ciborium::from_reader(&include_bytes!("../assets/apa.cbor")[..]).expect("bundled APA style")
    });
    let selected = match name {
        "ieee" | "institute-of-electrical-and-electronics-engineers" => &*IEEE,
        "apa" | "american-psychological-association" => &*APA,
        _ => return Err("unknown style".into()),
    };
    let Style::Independent(style) = selected else {
        return Err("dependent style".into());
    };
    Ok((Cow::Borrowed(style), &*EN))
}

#[cfg(feature = "full-archive")]
pub(super) fn load(name: &str) -> Result<Tables> {
    use hayagriva::archive::{ArchivedStyle, locales};
    static LOCALES: LazyLock<Vec<Locale>> = LazyLock::new(locales);
    let Style::Independent(style) = ArchivedStyle::by_name(name).ok_or("unknown style")?.get()
    else {
        return Err("dependent style".into());
    };
    Ok((Cow::Owned(style), &LOCALES))
}

#[cfg(test)]
mod tests {
    use super::load;
    use hayagriva::citationberg::LocaleCode;

    #[test]
    fn native_styles_use_us_english_by_default() {
        for name in ["ieee", "apa"] {
            let (style, locales) = load(name).unwrap();
            let language = style
                .default_locale
                .clone()
                .unwrap_or_else(LocaleCode::en_us);
            assert_eq!(language, LocaleCode::en_us());
            assert!(locales.iter().any(|l| l.lang.as_ref() == Some(&language)));
            if !cfg!(feature = "full-archive") {
                assert_eq!(locales.len(), 1);
            }
        }
    }

    #[test]
    fn archive_selection_is_explicit() {
        assert_eq!(load("vancouver").is_ok(), cfg!(feature = "full-archive"));
        assert!(load("unknown-notum-style").is_err());
    }

    #[cfg(feature = "full-archive")]
    #[test]
    fn bundled_tables_match_the_locked_hayagriva_archive() {
        use hayagriva::citationberg::{Locale, Style};
        for (name, bytes) in [
            ("apa", &include_bytes!("../assets/apa.cbor")[..]),
            ("ieee", &include_bytes!("../assets/ieee.cbor")[..]),
        ] {
            let (style, locales) = load(name).unwrap();
            let bundled: Style = ciborium::from_reader(bytes).unwrap();
            assert_eq!(Style::Independent(style.into_owned()), bundled);
            let en: Locale =
                ciborium::from_reader(&include_bytes!("../assets/en-US.cbor")[..]).unwrap();
            assert!(locales.contains(&en));
        }
    }
}
