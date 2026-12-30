use alloc::collections::BTreeMap;

use crate::text::{
    FontFamily,
    face_store::{FaceStore, FontFaceKey},
    font_provider::FontProviders,
};

/// Index of a [`Family`] in `FontsImpl`.
///
/// Cheaper to pass around and look up than a [`FontFamily`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FamilyKey(pub(crate) usize);

/// A text glyph and an emoji can share their first scalar (e.g. "1" and "1️⃣").
/// Resolve the Unicode default only on cache misses, keeping ordinary text cheap.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Presentation {
    Default,
    Text,
    Emoji,
}

impl Presentation {
    fn for_cluster(base: char, cluster: &str) -> Self {
        if !cfg!(feature = "color_fonts") || base.len_utf8() == cluster.len() {
            return Self::Default;
        }
        let rest = &cluster[base.len_utf8()..];
        if rest.starts_with('\u{fe0e}') {
            return Self::Text;
        }
        if base.is_ascii() {
            // Digits, # and * are emoji bases only as part of keycaps.
            if matches!(base, '0'..='9' | '#' | '*') && rest.ends_with('\u{20e3}') {
                return Self::Emoji;
            }
            return Self::Default;
        }
        if rest.starts_with('\u{fe0f}')
            || rest.contains('\u{200d}')
            || matches!(rest.chars().next(), Some('\u{1f3fb}'..='\u{1f3ff}'))
        {
            return Self::Emoji;
        }
        Self::Default
    }

    #[cfg(feature = "color_fonts")]
    fn wants_color(self, base: char) -> bool {
        use unicode_properties::emoji::{EmojiStatus, UnicodeEmoji as _};

        match self {
            Self::Text => false,
            Self::Emoji => base.emoji_status() != EmojiStatus::NonEmoji,
            Self::Default => matches!(
                base.emoji_status(),
                EmojiStatus::EmojiPresentation
                    | EmojiStatus::EmojiPresentationAndModifierBase
                    | EmojiStatus::EmojiPresentationAndEmojiComponent
                    | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
            ),
        }
    }
}

/// The fallback chain of one [`FontFamily`], and the caches for resolving chars against it.
///
/// This is the only place that decides which face renders a given char:
/// first the fonts the [`FontProviders`] install up front (the configured fonts),
/// then fonts they discover on demand, then the `.notdef` glyph ("tofu") of the primary face.
#[derive(Debug)]
pub(crate) struct Family {
    name: FontFamily,

    /// Faces in priority order: the primary first, then the fallbacks.
    ///
    /// Configured fonts first, then any discovered by the [`FontProviders`].
    chain: Vec<FontFaceKey>,

    /// Cache: `(char, presentation) → which face in the fallback chain owns this char`.
    ///
    /// Location-independent (fallback choice depends on charmap support and presentation,
    /// not on variation coordinates).
    face_cache: ahash::HashMap<(char, Presentation), FontFaceKey>,

    /// Lazily calculated: every supported char, and the names of the faces that have it.
    characters: Option<BTreeMap<char, Vec<String>>>,
}

impl Family {
    /// Install the fonts the providers want for `name` up front, in provider order.
    pub fn new(name: &FontFamily, faces: &mut FaceStore, providers: &FontProviders) -> Self {
        let mut chain: Vec<FontFaceKey> = Vec::new();
        for insert in providers.fonts_for_family(name) {
            match faces.install(&insert.name, &insert.data) {
                Ok(key) => {
                    if !chain.contains(&key) {
                        chain.push(key);
                    }
                }
                Err(err) => {
                    panic!("Error parsing {:?} TTF/OTF font file: {err}", insert.name);
                }
            }
        }
        if chain.is_empty() {
            if cfg!(feature = "default_fonts") {
                log::error!("No font provider has any font for FontFamily::{name:?}");
            } else {
                log::error!(
                    "No font provider has any font for FontFamily::{name:?}. \
                     No text will be visible. \
                     Enable the `default_fonts` feature of `epaint`/`egui` to bundle fonts, \
                     or install a `FontProvider` of your own."
                );
            }
        }

        Self {
            name: name.clone(),
            chain,
            face_cache: Default::default(),
            characters: None,
        }
    }

    #[inline]
    pub fn name(&self) -> &FontFamily {
        &self.name
    }

    /// The primary face, if any.
    #[inline]
    pub fn primary(&self) -> Option<FontFaceKey> {
        self.chain.first().copied()
    }

    /// Find which face in the fallback chain owns `c`.
    ///
    /// Location-independent: fallback choice depends only on charmap support.
    /// Asks the [`FontProviders`] when no face has `c`,
    /// and falls back to the primary face (whose `.notdef` glyph we then render)
    /// when they have no font for it either.
    #[inline]
    pub fn resolve(
        &mut self,
        faces: &mut FaceStore,
        providers: &mut FontProviders,
        c: char,
    ) -> FontFaceKey {
        let mut utf8 = [0_u8; 4];
        let cluster = c.encode_utf8(&mut utf8);
        self.resolve_cluster(faces, providers, cluster)
    }

    /// Like [`Self::resolve`] for the first char of `cluster`,
    /// but lets the [`FontProviders`] see the whole grapheme cluster.
    #[inline]
    pub fn resolve_cluster(
        &mut self,
        faces: &mut FaceStore,
        providers: &mut FontProviders,
        cluster: &str,
    ) -> FontFaceKey {
        let Some(base_char) = cluster.chars().next() else {
            return self.notdef_face();
        };
        let presentation = Presentation::for_cluster(base_char, cluster);
        if let Some(font_key) = self.face_cache.get(&(base_char, presentation)) {
            return *font_key;
        }
        self.resolve_slow(faces, providers, cluster, base_char, presentation)
    }

    #[cold]
    fn resolve_slow(
        &mut self,
        faces: &mut FaceStore,
        providers: &mut FontProviders,
        cluster: &str,
        c: char,
        presentation: Presentation,
    ) -> FontFaceKey {
        // The base can be an ordinary text character in the primary font. Look for an
        // installed color face before falling back to the usual order for that character.
        #[cfg(feature = "color_fonts")]
        let color = if presentation.wants_color(c) {
            self.chain.iter().copied().find(|&key| {
                faces.get_mut(key).is_some_and(|face| {
                    face.has_color_tables() && face.glyph_id_resolution(c).is_some()
                })
            })
        } else {
            None
        };
        #[cfg(not(feature = "color_fonts"))]
        let color: Option<FontFaceKey> = None;
        let font_key = color
            .or_else(|| self.find_face_for_char(c, faces))
            // …and if none of them has the char, ask the providers for a new font:
            .or_else(|| self.discover(faces, providers, cluster))
            // No font has the char, so we will render the `.notdef` glyph ("tofu"):
            .unwrap_or_else(|| {
                log::debug!(
                    "No font for {c:?} (U+{:04X}) in {:?}: rendering the tofu glyph instead",
                    c as u32,
                    self.name
                );
                self.notdef_face()
            });
        self.face_cache.insert((c, presentation), font_key);
        font_key
    }

    /// The face whose `.notdef` glyph ("tofu") we render for chars no face has.
    #[inline]
    fn notdef_face(&self) -> FontFaceKey {
        self.primary().unwrap_or(FontFaceKey::INVALID)
    }

    /// Ask the providers for a new font with the first char of `cluster`, and append it to the chain.
    fn discover(
        &mut self,
        faces: &mut FaceStore,
        providers: &mut FontProviders,
        cluster: &str,
    ) -> Option<FontFaceKey> {
        let key = providers.discover(faces, &self.name, cluster)?;
        if !self.chain.contains(&key) {
            self.chain.push(key);
            self.characters = None;
        }
        Some(key)
    }

    /// The first face in the whole chain whose charmap supports `c`.
    fn find_face_for_char(&self, c: char, faces: &mut FaceStore) -> Option<FontFaceKey> {
        Self::find_face_for_char_in(&self.chain, c, faces)
    }

    /// The first of `chain` whose charmap supports `c`.
    ///
    /// Does not touch [`Self::face_cache`].
    fn find_face_for_char_in(
        chain: &[FontFaceKey],
        c: char,
        faces: &mut FaceStore,
    ) -> Option<FontFaceKey> {
        chain.iter().copied().find(|&key| {
            faces
                .get_mut(key)
                .is_some_and(|face| face.glyph_id_resolution(c).is_some())
        })
    }

    /// The names of the faces in the fallback chain, in priority order.
    pub fn face_names(&self, faces: &FaceStore) -> Vec<String> {
        self.chain
            .iter()
            .filter_map(|key| faces.get(*key))
            .map(|face| face.name().to_owned())
            .collect()
    }

    /// All supported characters, and in which faces they are available.
    pub fn characters(&mut self, faces: &FaceStore) -> &BTreeMap<char, Vec<String>> {
        self.characters.get_or_insert_with(|| {
            let mut characters: BTreeMap<char, Vec<String>> = Default::default();
            for key in &self.chain {
                let Some(face) = faces.get(*key) else {
                    continue;
                };
                for chr in face.characters() {
                    characters
                        .entry(chr)
                        .or_default()
                        .push(face.name().to_owned());
                }
            }
            characters
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Presentation;

    #[cfg(not(feature = "color_fonts"))]
    #[test]
    fn monochrome_builds_share_the_base_face_across_presentations() {
        for cluster in ["1", "1️⃣", "❤︎", "❤️", "❤️‍🔥", "⚡", "⚡︎"] {
            let base = cluster.chars().next().unwrap();
            assert_eq!(
                Presentation::for_cluster(base, cluster),
                Presentation::Default
            );
        }
    }

    #[cfg(feature = "color_fonts")]
    #[test]
    fn text_and_emoji_with_the_same_base_do_not_share_a_cache_entry() {
        for (text, emoji) in [
            ("1", "1️⃣"),
            ("#", "#⃣"),
            ("*", "*️⃣"),
            ("❤", "❤️"),
            ("❤", "❤‍🔥"),
            ("©", "©️"),
            ("⚡︎", "⚡"),
        ] {
            let base = text.chars().next().unwrap();
            let plain = Presentation::for_cluster(base, text);
            let color = Presentation::for_cluster(base, emoji);
            assert_ne!(plain, color);
            assert!(!plain.wants_color(base), "{text}");
            assert!(color.wants_color(base), "{emoji}");
        }
        for text in ["1", "1\u{fe0f}", "a\u{301}", "क्‍ष", "✖", "™"] {
            let base = text.chars().next().unwrap();
            assert!(!Presentation::for_cluster(base, text).wants_color(base));
        }
    }
}
