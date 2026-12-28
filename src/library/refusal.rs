use std::fmt;

use anyhow::Result;

use super::validate_text;

#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    Stale,
    Expired,
    AlreadyReviewed,
    NothingNew,
    PendingReview,
    Busy,
    NotReady(&'static str),
    Disconnected,
    NotFound,
    Conflict,
    Invalid {
        field: &'static str,
        message: String,
    },
}

impl Refusal {
    pub fn invalid(field: &'static str, message: impl Into<String>) -> Self {
        Self::Invalid {
            field,
            message: message.into(),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stale => "Something changed since this was opened",
            Self::Expired => "This review expired",
            Self::AlreadyReviewed => "This result was already reviewed",
            Self::NothingNew => "This result repeats evidence that you already have",
            Self::PendingReview => "A scheduled result is waiting for your review",
            Self::Busy => "NeedHound is already working on this",
            Self::Disconnected => "This project is disconnected",
            Self::NotFound => "This is not in your library",
            Self::Conflict => "A different result was already accepted",
            Self::NotReady(message) => message,
            Self::Invalid { field, message } => return write!(f, "{field}: {message}"),
        })
    }
}

impl std::error::Error for Refusal {}

pub fn check_field(field: &'static str, value: &str, limit: usize) -> Result<()> {
    let message = if value.trim().is_empty() {
        "Write something here.".to_owned()
    } else if value.len() > limit {
        format!("Shorten this to {limit} bytes. It has {}.", value.len())
    } else if validate_text(value, limit).is_err() {
        "Use plain text without hidden characters or line breaks.".to_owned()
    } else {
        return Ok(());
    };
    Err(Refusal::invalid(field, message).into())
}

pub fn check_line(field: &'static str, value: Option<&str>, limit: usize) -> Result<()> {
    let Some(value) = value else { return Ok(()) };
    let length = value.chars().count();
    if length > limit {
        let message = format!("Shorten this to {limit} characters. It has {length}.");
        return Err(Refusal::invalid(field, message).into());
    }
    check_field(field, value, limit * 4)
}
