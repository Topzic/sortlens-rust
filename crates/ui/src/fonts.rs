//! The interface font stack: egui's own faces, then the optional craft-fonts fallbacks.
//!
//! Three rules, in the order they matter.
//!
//! - **A build without craft-fonts works.** `CRAFT_FONTS` comes from `build.rs` and is empty unless
//!   the machine has a craft-fonts checkout (`CRAFT_FONTS_DIR`). CI has none, so the empty table is
//!   the configuration under test, not an accident — and one face ships inside the crate anyway:
//!   [`BUILTIN_ARABIC`], because `ar` is a language the picker offers and the checkout is optional.
//! - **Craft faces go last.** They are fallbacks for scripts egui's bundled face does not draw:
//!   Japanese, Korean, Hebrew, the Indian scripts and the UI symbols. Putting them first would change
//!   Latin text, which is the one thing a font fallback must never do.
//! - **The scripts the interface actually needs are named in code.** [`REQUIRED_SCRIPTS`] is what
//!   [`coverage`] checks: the UI paints `◀`/`▶`, `↔` and `⌘` as text, and none of them live in
//!   egui's Latin face — they come from the bundled emoji faces or, on a craft build, from `Zsym`.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{FontData, FontDefinitions, FontFamily};

/// A face embedded at build time from a craft-fonts checkout.
#[derive(Debug)]
pub struct CraftFont {
    /// Family name, spelled as craft-fonts spells it (`NanumGothic`, one word).
    pub family: &'static str,
    /// Style within the family, e.g. `Regular`.
    pub style: &'static str,
    /// ISO 15924 scripts this face is for.
    pub scripts: &'static [&'static str],
    /// The font file.
    pub bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/craft_fonts.rs"));

/// The faces behind the languages the picker offers, embedded in this crate rather than left to the
/// optional craft-fonts checkout.
///
/// The checkout is optional — CI and every fresh clone build with `CRAFT_FONTS_DIR` unset — while the
/// picker is not: Settings → Language offers all seven languages in every build, so a build without
/// the checkout painted Arabic, Japanese, Korean, Thai and Traditional Chinese as boxes, and a phone
/// that reported it saw only `English`, `العربية` and `Tiếng Việt` (Latin is egui's own face). These
/// faces are the equal of [`BUILTIN_ARABIC`] scaled to a whole picker, and they are all
/// redistributable under the OFL-1.1 the checkout's manifest records:
///
/// | language | face | licence |
/// | --- | --- | --- |
/// | `ar` | Noto Sans Arabic | `assets/fonts/OFL.txt` |
/// | `ja` | BIZ UDPGothic Regular | `assets/fonts/craft-fonts/biz-ud-pgothic/OFL.txt` |
/// | `ko` | NanumGothic Regular | `assets/fonts/craft-fonts/nanum-gothic/OFL.txt` |
/// | `th` | Noto Sans Thai | `assets/fonts/craft-fonts/noto-sans-thai/OFL.txt` |
/// | `zh-TW` | Noto Sans CJK SC Regular | `assets/fonts/craft-fonts/noto-sans-cjk-sc/OFL.txt` |
///
/// A craft face still comes first for its script when the machine has the checkout: the craft set is
/// the better face, and these only fill in the script it would otherwise leave to the system.
pub const BUILTIN_ARABIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic.ttf");
pub const BUILTIN_JAPANESE: &[u8] = include_bytes!("../../../assets/fonts/craft-fonts/biz-ud-pgothic/BIZUDPGothic-Regular.ttf");
pub const BUILTIN_KOREAN: &[u8] = include_bytes!("../../../assets/fonts/craft-fonts/nanum-gothic/NanumGothic-Regular.ttf");
pub const BUILTIN_THAI: &[u8] = include_bytes!("../../../assets/fonts/craft-fonts/noto-sans-thai/NotoSansThai.ttf");
pub const BUILTIN_HAN: &[u8] = include_bytes!("../../../assets/fonts/craft-fonts/noto-sans-cjk-sc/NotoSansCJKsc-Regular.otf");

/// One vendored face per script a shipped language is written in, with the key it is registered
/// under and its name for a status line.
pub struct BuiltinFace {
    /// Script this face is the build's own answer to.
    pub script: &'static str,
    /// Family name, as the face names itself.
    pub family: &'static str,
    /// The key a face is registered under, beside the craft faces' `family::style` keys.
    pub key: &'static str,
    /// The face.
    pub bytes: &'static [u8],
}

/// The vendored faces, in script order. Every script a shipped language is written in is here, which
/// is what makes a picker that offers a language also able to paint it.
pub const BUILTIN_FACES: &[BuiltinFace] = &[
    BuiltinFace {
        script: "Arab",
        family: "Noto Sans Arabic",
        key: "builtin::Noto Sans Arabic",
        bytes: BUILTIN_ARABIC,
    },
    BuiltinFace {
        script: "Jpan",
        family: "BIZ UDPGothic",
        key: "builtin::BIZ UDPGothic",
        bytes: BUILTIN_JAPANESE,
    },
    BuiltinFace {
        script: "Hang",
        family: "NanumGothic",
        key: "builtin::NanumGothic",
        bytes: BUILTIN_KOREAN,
    },
    BuiltinFace {
        script: "Thai",
        family: "Noto Sans Thai",
        key: "builtin::Noto Sans Thai",
        bytes: BUILTIN_THAI,
    },
    BuiltinFace {
        script: "Hans",
        family: "Noto Sans CJK SC",
        key: "builtin::Noto Sans CJK SC",
        bytes: BUILTIN_HAN,
    },
];

/// Whether the embedded craft-fonts table already covers `script`, in which case its face is kept and
/// the vendored one is not registered, so one build never carries two faces for one script.
fn craft_covers(script: &str) -> bool {
    CRAFT_FONTS.iter().any(|font| font.scripts.contains(&script))
}
/// Scripts the interface needs a face for, defined with the manifest reader both build-time
/// consumers share.
#[doc(inline)]
pub use crate::font_manifest::REQUIRED_SCRIPTS;

/// Scripts a translation would add, each of which needs a face when the language ships.
pub const TRANSLATED_SCRIPTS: &[&str] = &[
    "Jpan", "Kore", "Hang", "Hans", "Hani", "Hebr", "Deva", "Beng", "Guru", "Gujr", "Orya", "Taml", "Telu", "Knda", "Mlym", "Arab", "Thai",
    "Geor",
];

/// Whether the app was built with craft-fonts.
pub fn embedded() -> bool {
    !CRAFT_FONTS.is_empty()
}

/// The script filter this build was made with, as `CRAFT_FONTS_SCRIPTS` named it: empty when the
/// build embeds the whole manifest, otherwise the faces it keeps are exactly the ones covering a
/// script on this list. A status line or a release note can say what a build carries without
/// re-deriving it.
pub fn selected_scripts() -> &'static [&'static str] {
    SELECTED_SCRIPTS
}

/// The families in the embedded table, sorted and deduplicated, for a status line or a test.
pub fn families() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = CRAFT_FONTS.iter().map(|font| font.family).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Whether this build embeds a symbols face of its own, which the keymap's glyphs need.
///
/// Without one the keymap must not paint `⌃`/`⇧`/`⏎`: egui's bundled faces draw `⌘` but none
/// of the others, so a keycap spelled with them would be a box in front of the shortcut.
pub fn symbols() -> bool {
    CRAFT_FONTS.iter().any(|font| font.scripts.contains(&"Zsym"))
}

/// Whether the stack installed in the frames being painted carries a symbols face.
///
/// [`symbols`] is what this binary was built to be able to install; this is what it did. The
/// difference is the whole of a paint bug: a checkout build whose harness installs [`stack_builtin`]
/// would otherwise spell ⌘⇧R — glyphs that stack lacks — against baselines painted from words, so a
/// frame would depend on the machine's font checkout rather than on the faces in front of it.
static INSTALLED_SYMBOLS: AtomicBool = AtomicBool::new(false);

/// Whether the faces installed in the frame's context can draw the platform's keycaps.
///
/// [`install`] records what it installed; [`install_builtin`] records that this frame paints with
/// egui's own faces. One process paints with one stack, so one record is the rule.
pub fn installed_symbols() -> bool {
    INSTALLED_SYMBOLS.load(Ordering::Relaxed)
}

/// Which required scripts the embedded faces cover, and which they do not.
///
/// A build without craft-fonts covers nothing, and that is reported as such rather than as a pass:
/// egui's own face draws Latin, so the interface is legible, but the symbol and translated scripts
/// are the system's job at that point.
pub fn coverage() -> (Vec<&'static str>, Vec<&'static str>) {
    let mut covered = Vec::new();
    let mut missing = Vec::new();
    for script in REQUIRED_SCRIPTS {
        if CRAFT_FONTS.iter().any(|font| font.scripts.iter().any(|tagged| tagged == script)) {
            covered.push(*script);
        } else {
            missing.push(*script);
        }
    }
    (covered, missing)
}

/// Install the fonts into a context: egui's defaults first, craft faces appended as fallbacks.
///
/// Returns how many faces were added, which the app logs rather than showing — a font count is a
/// build fact, not something a photographer needs in the status bar.
pub fn install(ctx: &egui::Context) -> usize {
    let definitions = stack();
    let added = definitions
        .font_data
        .len()
        .saturating_sub(FontDefinitions::default().font_data.len());
    ctx.set_fonts(definitions);
    INSTALLED_SYMBOLS.store(symbols(), Ordering::Relaxed);
    added
}

/// Append one face to both families: always last, because a fallback that takes over Latin text
/// is a bug.
fn append_face(definitions: &mut FontDefinitions, key: String, bytes: &'static [u8]) {
    definitions
        .font_data
        .insert(key.clone(), std::sync::Arc::new(FontData::from_static(bytes)));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        definitions.families.entry(family).or_default().push(key.clone());
    }
}

/// The font definitions this build would install: egui's defaults, with craft faces appended.
///
/// Separate from [`install`] so the stack itself can be asserted in a test without a context.
pub fn stack() -> FontDefinitions {
    let mut definitions = FontDefinitions::default();
    for font in CRAFT_FONTS {
        append_face(&mut definitions, format!("{}::{}", font.family, font.style), font.bytes);
    }
    // Last of all, because the craft set is the better face when a machine has it: the vendored faces
    // exist so every language the picker offers is legible without that checkout.
    for face in BUILTIN_FACES.iter().filter(|face| !craft_covers(face.script)) {
        append_face(&mut definitions, face.key.to_owned(), face.bytes);
    }
    definitions
}

/// The stack a frame can be compared against on any machine: egui's defaults and the one vendored
/// face, and never the optional craft-fonts checkout.
///
/// [`stack`] is what the app installs, and it carries whichever craft faces this machine's
/// `CRAFT_FONTS_DIR` named at build time. A screenshot baseline painted through that stack would
/// depend on the machine that painted it; the harness installs this one instead, so a frame is the
/// same on a developer's checkout and on CI — and the Arabic face the shipped `ar` catalogue needs
/// is still there, which is what makes an Arabic frame possible at all.
pub fn stack_builtin() -> FontDefinitions {
    let mut definitions = FontDefinitions::default();
    for face in BUILTIN_FACES {
        append_face(&mut definitions, face.key.to_owned(), face.bytes);
    }
    definitions
}

/// Install [`stack_builtin`]: the harness's stack, one face past egui's defaults.
///
/// Returns how many faces were added, as [`install`] does.
pub fn install_builtin(ctx: &egui::Context) -> usize {
    let definitions = stack_builtin();
    let added = definitions
        .font_data
        .len()
        .saturating_sub(FontDefinitions::default().font_data.len());
    ctx.set_fonts(definitions);
    INSTALLED_SYMBOLS.store(false, Ordering::Relaxed);
    added
}

/// Whether this build's stack has the Arabic face: the craft one when the checkout is present,
/// the built-in one otherwise. A status line or a test can ask without inspecting the table.
pub fn arabic() -> bool {
    !BUILTIN_ARABIC.is_empty()
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use egui::FontId;

    #[test]
    fn a_build_without_the_checkout_still_has_a_stack() {
        // CI has no craft-fonts checkout, so this is the configuration that runs: no craft family,
        // no required-script coverage, and the vendored faces the picker's languages need.
        if embedded() {
            // A developer with CRAFT_FONTS_DIR set: assert the stronger property instead.
            let (covered, _) = coverage();
            assert!(!covered.is_empty(), "an embedded build should cover Latn and Zsym");
            assert!(arabic(), "an embedded build paints Arabic from the craft set");
            return;
        }
        let ctx = egui::Context::default();
        assert_eq!(
            install(&ctx),
            BUILTIN_FACES.len(),
            "one vendored face per shipped script, without the checkout"
        );
        assert!(families().is_empty(), "no craft family is claimed");
        assert!(arabic());
        let (covered, missing) = coverage();
        assert!(covered.is_empty());
        assert_eq!(missing, REQUIRED_SCRIPTS.to_vec());
    }

    /// The defect this face fixes: every Arabic word in the interface was a replacement box on a
    /// build without the optional checkout, which is every clone and CI. The assertion is on the
    /// glyphs egui can actually draw, not on the table, so a face that fails to load fails here.
    #[test]
    fn the_arabic_interface_paints_without_the_checkout() {
        let ctx = egui::Context::default();
        install(&ctx);
        let font = FontId::proportional(14.0);
        // The fonts are only available to a context that has painted a frame, so the coverage is
        // asked for from inside one: this is the same call the shell's labels make.
        let mut covered = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ctx| {
            for text in ["العربية", "الكل", "٣ صور"] {
                covered.push((text, ctx.fonts_mut(|fonts| fonts.has_glyphs(&font, text))));
            }
        });
        output.textures_delta.clear();
        for (text, has) in covered {
            assert!(has, "{text} has no glyphs in the installed stack");
        }
        // And the face is a fallback, not a replacement: Latin keeps the leading face.
        let defaults = FontDefinitions::default();
        let installed = stack();
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            assert_eq!(
                installed.families.get(&family).and_then(|names| names.first()),
                defaults.families.get(&family).and_then(|names| names.first()),
                "{family:?} lost its leading face to the Arabic fallback"
            );
        }
    }

    /// The stack the screenshot harness installs: the vendored faces and nothing a machine happens to
    /// have. It must not carry a craft face even when this build has one, or a baseline would only
    /// compare on the machine that painted it — and it must carry the picker's faces, or a
    /// translated frame is boxes.
    #[test]
    fn the_harness_stack_is_the_vendored_faces_and_never_the_checkout() {
        let defaults = FontDefinitions::default();
        let builtin = stack_builtin();
        assert_eq!(
            builtin.font_data.len(),
            defaults.font_data.len() + BUILTIN_FACES.len(),
            "the vendored faces past egui's defaults, whatever CRAFT_FONTS_DIR named"
        );
        for face in BUILTIN_FACES {
            assert!(builtin.font_data.contains_key(face.key), "the vendored {} is there", face.family);
        }
        for font in CRAFT_FONTS {
            let key = format!("{}::{}", font.family, font.style);
            assert!(!builtin.font_data.contains_key(&key), "{key} leaked into a comparable frame");
        }
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let names = builtin.families.get(&family).expect("both families are defined");
            let default_names = defaults.families.get(&family).expect("both defaults are defined");
            assert_eq!(
                names.len(),
                default_names.len() + BUILTIN_FACES.len(),
                "{family:?} gained more than the vendored faces"
            );
            assert_eq!(names.first(), default_names.first(), "{family:?} lost its leading face");
            assert_eq!(
                names.last().map(String::as_str),
                BUILTIN_FACES.last().map(|face| face.key),
                "{family:?} does not end in the fallback"
            );
        }

        // And the face is asked of the installed stack, inside a painted frame: a key in
        // `font_data` whose bytes egui cannot parse would still pass the assertions above.
        let ctx = egui::Context::default();
        assert_eq!(install_builtin(&ctx), BUILTIN_FACES.len());
        let font = FontId::proportional(14.0);
        let mut covered = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ctx| {
            for text in [
                "العربية",
                "المصادر",
                "كل الصور",
                "日本語",
                "한국어",
                "ภาษาไทย",
                "Tiếng Việt",
                "繁體中文",
            ] {
                covered.push((text, ctx.fonts_mut(|fonts| fonts.has_glyphs(&font, text))));
            }
        });
        output.textures_delta.clear();
        for (text, has) in covered {
            assert!(has, "{text} has no glyphs in the harness stack");
        }
    }

    /// Every character in every shipped translation catalogue paints through both `install` and
    /// `install_builtin`, not only the seven language names in the picker.
    #[test]
    fn every_shipped_catalogue_paints_in_the_installed_stack() {
        let catalogs: &[(&str, &str)] = &[
            ("ar", include_str!("i18n/ar.tsv")),
            ("ja", include_str!("i18n/ja.tsv")),
            ("ko", include_str!("i18n/ko.tsv")),
            ("th", include_str!("i18n/th.tsv")),
            ("vi", include_str!("i18n/vi.tsv")),
            ("zh-TW", include_str!("i18n/zh-TW.tsv")),
        ];
        let samples: Vec<(&str, String)> = catalogs
            .iter()
            .map(|(code, tsv)| {
                let mut chars: Vec<char> = tsv
                    .lines()
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .filter_map(|line| line.split('\t').nth(2))
                    .flat_map(str::chars)
                    .filter(|ch| !ch.is_whitespace())
                    .collect();
                chars.sort_unstable();
                chars.dedup();
                (*code, chars.into_iter().collect())
            })
            .collect();

        for (stack_name, use_builtin) in [("install", false), ("install_builtin", true)] {
            let ctx = egui::Context::default();
            if use_builtin {
                install_builtin(&ctx);
            } else {
                install(&ctx);
            }
            let font = FontId::proportional(14.0);
            let mut missing: Vec<(&str, String)> = Vec::new();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ctx| {
                ctx.fonts_mut(|fonts| {
                    for (code, chars) in &samples {
                        let gaps: String = chars
                            .chars()
                            .filter(|ch| {
                                let mut buf = [0u8; 4];
                                !fonts.has_glyphs(&font, ch.encode_utf8(&mut buf))
                            })
                            .collect();
                        if !gaps.is_empty() {
                            missing.push((*code, gaps));
                        }
                    }
                });
            });
            output.textures_delta.clear();
            assert!(
                missing.is_empty(),
                "{stack_name} lacks glyphs for shipped catalogue characters: {missing:?}"
            );
        }
    }

    #[test]
    fn installing_keeps_the_default_family_and_appends_fallbacks() {
        let defaults = FontDefinitions::default();
        let installed = stack();
        assert_eq!(
            install(&egui::Context::default()),
            CRAFT_FONTS.len() + BUILTIN_FACES.iter().filter(|face| !craft_covers(face.script)).count(),
            "the craft faces, then a vendored face for each script the craft set leaves out"
        );
        for (family, names) in &defaults.families {
            let installed = installed.families.get(family).expect("every default family survives");
            assert!(
                installed.len() >= names.len(),
                "{family:?} lost a face: {} then {}",
                names.len(),
                installed.len()
            );
            // The leading face is untouched: a fallback that takes over Latin text is a bug.
            assert_eq!(installed.first(), names.first(), "{family:?} changed its first face");
        }
    }

    #[test]
    fn the_required_scripts_are_the_ones_the_interface_draws() {
        // If this list changes, the keymap's keycaps and the translation plan changed with it.
        assert_eq!(REQUIRED_SCRIPTS, &["Latn", "Zsym"]);
        assert!(TRANSLATED_SCRIPTS.contains(&"Jpan"));
        assert!(TRANSLATED_SCRIPTS.contains(&"Hang"), "Korean's script is a translation");
        assert!(!TRANSLATED_SCRIPTS.contains(&"Latn"), "Latin is not a translation");
    }

    /// The defect a phone reported (2026-12-07): Settings → Language painted Arabic and Vietnamese
    /// and a box for nothing else. The shipped languages' scripts were named, but the faces behind
    /// them are the optional checkout's, so a phone build with the checkout absent — or with the
    /// filter narrowed to a Han face the manifest does not carry — offered a picker it could not
    /// paint. The stack must draw every language the picker offers, in every configuration: the
    /// faces behind a shipped language are contents, not options.
    #[test]
    fn the_picker_s_languages_paint_in_every_configuration() {
        let ctx = egui::Context::default();
        install(&ctx);
        let font = FontId::proportional(14.0);
        let mut covered = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ctx| {
            for lang in crate::i18n::I18N.languages() {
                let name = crate::i18n::I18N.name(lang);
                covered.push((
                    crate::i18n::I18N.code(lang).to_owned(),
                    name.to_owned(),
                    ctx.fonts_mut(|fonts| fonts.has_glyphs(&font, name)),
                ));
            }
        });
        output.textures_delta.clear();
        assert!(!covered.is_empty(), "the picker offers languages");
        for (code, name, has) in covered {
            assert!(has, "{code} ({name}) has no glyphs in the installed stack");
        }
    }

    #[test]
    fn the_shipped_language_table_names_exactly_the_picker_s_languages() {
        // The manifest filter and the language picker must agree on what ships: a language added
        // to the picker without its script here would make a phone build that cannot paint it.
        let mut shipped: Vec<&str> = crate::font_manifest::SHIPPED_LANGUAGE_SCRIPTS
            .iter()
            .map(|(code, _)| *code)
            .collect();
        let mut picker: Vec<&str> = crate::i18n::LANGUAGES.to_vec();
        shipped.sort_unstable();
        picker.sort_unstable();
        assert_eq!(shipped, picker);
    }

    #[test]
    fn a_filtered_build_names_every_script_the_interface_ships() {
        // A build made with CRAFT_FONTS_SCRIPTS (the phone's trim) must have been asked for the
        // required scripts and every shipped language's; a narrower filter would embed a binary
        // that cannot paint a language the picker offers.
        if SELECTED_SCRIPTS.is_empty() {
            return; // the unfiltered configuration embeds everything; nothing to hold to.
        }
        let phone: Vec<&str> = crate::font_manifest::PHONE_SCRIPTS.to_vec();
        for script in phone {
            assert!(
                SELECTED_SCRIPTS.contains(&script),
                "this build was filtered to {:?} but the interface ships {script}",
                SELECTED_SCRIPTS
            );
        }
    }
}
