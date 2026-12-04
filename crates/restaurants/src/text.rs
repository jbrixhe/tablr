//! Guest-facing text, one version per language the Restaurant offers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::SetupError;

/// A text in several languages, keyed by language code: `{"fr": "Terrasse", "en": "Terrace"}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Translated(pub BTreeMap<String, String>);

impl Translated {
    /// Builds a text from `(language, text)` pairs.
    pub fn of<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self(
            pairs
                .into_iter()
                .map(|(lang, text)| (lang.to_owned(), text.to_owned()))
                .collect(),
        )
    }

    /// The text in `lang`, or in the Restaurant's default language.
    pub fn get<'a>(&'a self, lang: &str, default_lang: &str) -> Option<&'a str> {
        self.0
            .get(lang)
            .or_else(|| self.0.get(default_lang))
            .map(String::as_str)
    }

    /// Checks the text against the Restaurant's languages: the default (first)
    /// one is required, and no other language may appear.
    pub(crate) fn validate(&self, what: &str, languages: &[String]) -> Result<(), SetupError> {
        let default = languages.first().map(String::as_str).unwrap_or("fr");
        if self.0.get(default).is_none_or(|t| t.trim().is_empty()) {
            return Err(SetupError::Invalid(format!(
                "{what} needs a text in {default}, the Restaurant's default language"
            )));
        }
        if let Some(extra) = self.0.keys().find(|l| !languages.contains(l)) {
            return Err(SetupError::Invalid(format!(
                "{what} has a text in {extra}, which the Restaurant does not offer"
            )));
        }
        Ok(())
    }

    /// Like [`validate`](Self::validate) for a text the Restaurant may leave
    /// out: empty is fine; otherwise the same rules, no blank versions, and at
    /// most `max_chars` characters in each language.
    pub(crate) fn validate_optional(
        &self,
        what: &str,
        languages: &[String],
        max_chars: usize,
    ) -> Result<(), SetupError> {
        if self.0.is_empty() {
            return Ok(());
        }
        if let Some((lang, _)) = self.0.iter().find(|(_, t)| t.trim().is_empty()) {
            return Err(SetupError::Invalid(format!("{what} is blank in {lang}")));
        }
        if let Some((lang, _)) = self.0.iter().find(|(_, t)| t.chars().count() > max_chars) {
            return Err(SetupError::Invalid(format!(
                "{what} is longer than {max_chars} characters in {lang}"
            )));
        }
        self.validate(what, languages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs() -> Vec<String> {
        vec!["fr".into(), "en".into()]
    }

    #[test]
    fn falls_back_to_the_default_language() {
        let t = Translated::of([("fr", "Terrasse")]);
        assert_eq!(t.get("en", "fr"), Some("Terrasse"));
    }

    #[test]
    fn requires_the_default_language() {
        let t = Translated::of([("en", "Terrace")]);
        assert!(matches!(
            t.validate("Area name", &langs()),
            Err(SetupError::Invalid(_))
        ));
    }

    #[test]
    fn an_optional_text_may_be_empty_but_not_blank_or_too_long() {
        assert!(
            Translated::default()
                .validate_optional("Note", &langs(), 10)
                .is_ok()
        );
        let blank = Translated::of([("fr", "Note"), ("en", " ")]);
        assert!(blank.validate_optional("Note", &langs(), 10).is_err());
        let long = Translated::of([("fr", "Une note bien trop longue")]);
        assert!(long.validate_optional("Note", &langs(), 10).is_err());
        let english_only = Translated::of([("en", "Note")]);
        assert!(
            english_only
                .validate_optional("Note", &langs(), 10)
                .is_err()
        );
    }

    #[test]
    fn rejects_languages_the_restaurant_does_not_offer() {
        let t = Translated::of([("fr", "Terrasse"), ("nl", "Terras")]);
        assert!(matches!(
            t.validate("Area name", &langs()),
            Err(SetupError::Invalid(_))
        ));
        assert!(
            Translated::of([("fr", "Terrasse"), ("en", "Terrace")])
                .validate("Area name", &langs())
                .is_ok()
        );
    }
}
