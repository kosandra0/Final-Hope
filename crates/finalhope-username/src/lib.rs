//! Username rules shared by every platform (ADR-0010).
//!
//! A username is a label, never proof of identity.

use serde::Serialize;

pub const MIN_LENGTH: usize = 3;
pub const MAX_LENGTH: usize = 24;

const CATALOGUE: &str = include_str!("../reserved_usernames.txt");

/// `name_...` is blocked for these, so nobody can pose as a system role.
const RESERVED_NAMESPACES: &[&str] = &[
    "admin",
    "system",
    "official",
    "support",
    "mod",
    "security",
    "finalhope",
];

/// A validated, canonical (lowercase ASCII) username.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Username(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsernameError {
    #[error("username is empty")]
    Empty,
    #[error("username is too short")]
    TooShort,
    #[error("username is too long")]
    TooLong,
    #[error("only English letters, digits and underscores are allowed")]
    InvalidCharacter,
    #[error("username must start with a letter")]
    MustStartWithLetter,
    #[error("underscores cannot be repeated or come last")]
    BadSeparator,
    #[error("username is reserved")]
    Reserved,
}

impl Username {
    pub fn parse(input: &str) -> Result<Self, UsernameError> {
        if input.is_empty() {
            return Err(UsernameError::Empty);
        }
        // Checked before lowercasing: some non-ASCII letters (such as the
        // Kelvin sign) lowercase to ASCII ones.
        if !input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(UsernameError::InvalidCharacter);
        }
        if !input.as_bytes()[0].is_ascii_alphabetic() {
            return Err(UsernameError::MustStartWithLetter);
        }
        if input.len() < MIN_LENGTH {
            return Err(UsernameError::TooShort);
        }
        if input.len() > MAX_LENGTH {
            return Err(UsernameError::TooLong);
        }
        if input.ends_with('_') || input.contains("__") {
            return Err(UsernameError::BadSeparator);
        }
        let canonical = input.to_ascii_lowercase();
        if is_reserved(&canonical) {
            return Err(UsernameError::Reserved);
        }
        Ok(Self(canonical))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn reserved_names() -> impl Iterator<Item = &'static str> {
    CATALOGUE
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn without_separators(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '_' | '-')).collect()
}

fn is_reserved(canonical: &str) -> bool {
    // Ignoring separators means `s_o_s` cannot stand in for `sos`.
    let compact = without_separators(canonical);
    reserved_names().any(|name| without_separators(name) == compact)
        || RESERVED_NAMESPACES.iter().any(|namespace| {
            canonical
                .strip_prefix(namespace)
                .is_some_and(|rest| rest.starts_with('_'))
        })
        || canonical.starts_with("final_hope_")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(input: &str) -> UsernameError {
        Username::parse(input).expect_err(input)
    }

    #[test]
    fn case_variants_share_one_canonical_name() {
        for input in ["Pibu", "pibu", "PIBU"] {
            assert_eq!(Username::parse(input).unwrap().as_str(), "pibu");
        }
    }

    #[test]
    fn length_limits_are_inclusive() {
        assert_eq!(err("ab"), UsernameError::TooShort);
        assert!(Username::parse("abc").is_ok());
        assert!(Username::parse(&"a".repeat(24)).is_ok());
        assert_eq!(err(&"a".repeat(25)), UsernameError::TooLong);
    }

    #[test]
    fn rejects_unsafe_characters() {
        for input in [
            " pibu",
            "pibu ",
            "pi bu",
            "pi\tbu",
            "pi\0bu",
            "pi-bu",
            "pi.bu",
            "pi\u{200b}bu",
            "pіbu",          // Cyrillic i
            "\u{212a}elvin", // Kelvin sign
            "../etc",
            "名前です",
        ] {
            assert_eq!(err(input), UsernameError::InvalidCharacter, "{input:?}");
        }
        assert_eq!(err(""), UsernameError::Empty);
        assert_eq!(err("1abc"), UsernameError::MustStartWithLetter);
        assert_eq!(err("_abc"), UsernameError::MustStartWithLetter);
        assert_eq!(err("abc_"), UsernameError::BadSeparator);
        assert_eq!(err("a__bc"), UsernameError::BadSeparator);
    }

    #[test]
    fn every_catalogue_entry_is_rejected_in_any_case() {
        assert_eq!(reserved_names().count(), 59);
        for name in reserved_names() {
            assert!(Username::parse(name).is_err(), "{name}");
            assert!(Username::parse(&name.to_uppercase()).is_err(), "{name}");
            assert!(is_reserved(name), "{name}");
        }
    }

    #[test]
    fn blocks_disguised_and_namespaced_reserved_names() {
        for input in [
            "s_o_s",
            "ad_min",
            "Admin_Pibu",
            "system_x",
            "official_news",
            "support_team",
            "mod_1",
            "security_x",
            "finalhope_bot",
            "final_hope_bot",
        ] {
            assert_eq!(err(input), UsernameError::Reserved, "{input}");
        }
    }

    #[test]
    fn allows_ordinary_near_matches() {
        for input in [
            "administratorial",
            "modern",
            "rooted",
            "systematic",
            "helper",
            "allan",
        ] {
            assert!(Username::parse(input).is_ok(), "{input}");
        }
    }
}
