use std::borrow::Cow;

use axum::{
    extract::{
        FromRequest, Request,
        rejection::{BytesRejection, JsonRejection},
    },
    response::{IntoResponse, Response},
};
use needhound::Refusal;
use serde::de::DeserializeOwned;
use serde_json::json;

use super::{Json, StatusCode};
use crate::{github, local::Refused};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Error {
    status: StatusCode,
    pub(super) code: &'static str,
    message: Cow<'static, str>,
    field: Option<&'static str>,
}

const fn error(status: StatusCode, code: &'static str, message: &'static str) -> Error {
    Error {
        status,
        code,
        message: Cow::Borrowed(message),
        field: None,
    }
}

pub(super) const SESSION: Error = error(
    StatusCode::FORBIDDEN,
    "session",
    "NeedHound restarted. Open this page again.",
);
pub(super) const NOT_FOUND: Error = error(
    StatusCode::NOT_FOUND,
    "not_found",
    "This is not in your library.",
);
const NO_METHOD: Error = error(
    StatusCode::METHOD_NOT_ALLOWED,
    "not_found",
    "NeedHound cannot do this here.",
);
pub(super) const STALE: Error = error(
    StatusCode::CONFLICT,
    "stale",
    "Something changed since this screen was opened. Look at it again.",
);
pub(super) const FILES_CHANGED: Error = Error {
    status: StatusCode::CONFLICT,
    code: "stale",
    message: Cow::Borrowed("The files are different from what you saw. Nothing was read."),
    field: Some("files"),
};
pub(super) const EXPIRED: Error = error(
    StatusCode::CONFLICT,
    "expired",
    "This review expired. Start it again.",
);
pub(super) const USED: Error = error(
    StatusCode::CONFLICT,
    "used",
    "This review was already used. Start it again.",
);
pub(super) const BUSY: Error = error(
    StatusCode::LOCKED,
    "busy",
    "NeedHound is already working on this. Wait until it finishes.",
);
pub(super) const DIALOG_OPEN: Error = error(
    StatusCode::LOCKED,
    "dialog_open",
    "Another folder window is open. Finish there first.",
);
pub(super) const DIALOG_TIMEOUT: Error = error(
    StatusCode::REQUEST_TIMEOUT,
    "dialog_timeout",
    "The folder window was open for five minutes. Nothing was read.",
);
pub(super) const NO_DIALOG: Error = error(
    StatusCode::SERVICE_UNAVAILABLE,
    "no_dialog",
    "NeedHound could not open a folder window on this computer.",
);
pub(super) const PENDING_REVIEW: Error = error(
    StatusCode::LOCKED,
    "pending_review",
    "A scheduled result is waiting. Review it first.",
);
pub(super) const TOO_LARGE: Error = error(
    StatusCode::PAYLOAD_TOO_LARGE,
    "too_large",
    "This is too long for NeedHound. Shorten it.",
);
pub(super) const INVALID: Error = error(
    StatusCode::UNPROCESSABLE_ENTITY,
    "invalid",
    "NeedHound does not understand this request.",
);
pub(super) const LOCAL: Error = error(
    StatusCode::INTERNAL_SERVER_ERROR,
    "local",
    "NeedHound could not read or write its library. Nothing was saved.",
);
pub(super) const RUN_OPEN: Error = error(
    StatusCode::CONFLICT,
    "run_open",
    "An agent run is open. Stop it first.",
);
pub(super) const SHARING_BLOCKED: Error = error(
    StatusCode::LOCKED,
    "sharing_blocked",
    "Sharing is turned off in Settings.",
);
pub(super) const DISK_FULL: Error = error(
    StatusCode::INTERNAL_SERVER_ERROR,
    "disk_full",
    "Your disk is full. Nothing was saved.",
);
const NOT_BUILT: Error = error(
    StatusCode::NOT_IMPLEMENTED,
    "not_built",
    "This part of NeedHound is not built yet.",
);

pub(super) async fn not_built() -> Error {
    NOT_BUILT
}

pub(super) async fn no_method() -> Error {
    NO_METHOD
}

pub(super) async fn not_found() -> Error {
    NOT_FOUND.because("NeedHound has nothing at this address.")
}

pub(super) fn invalid(field: &'static str, message: impl Into<Cow<'static, str>>) -> Error {
    Error {
        message: message.into(),
        field: Some(field),
        ..INVALID
    }
}

impl Error {
    pub(super) fn message(&self) -> &str {
        &self.message
    }

    pub(super) fn on(self, field: &'static str) -> Self {
        Self {
            field: Some(field),
            ..self
        }
    }

    pub(super) fn because(self, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            message: message.into(),
            ..self
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut body = json!({"code":self.code, "message":self.message});
        if let Some(field) = self.field {
            body["field"] = json!(field);
        }
        (self.status, Json(json!({"error":body}))).into_response()
    }
}

impl From<Refusal> for Error {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Stale => STALE,
            Refusal::Expired => EXPIRED,
            Refusal::AlreadyReviewed => Self {
                code: "already_reviewed",
                ..STALE.because("This was already reviewed, here or in another window.")
            },
            Refusal::NothingNew => Self {
                code: "nothing_new",
                ..STALE.because("This result repeats evidence that you already have.")
            },
            Refusal::Conflict => STALE.because("A different result was already accepted."),
            Refusal::PendingReview => PENDING_REVIEW,
            Refusal::Busy => BUSY,
            Refusal::NotReady(message) => BUSY.because(message),
            Refusal::Disconnected => Self {
                code: "disconnected",
                ..BUSY.because("This project is disconnected. Read it again to reconnect it.")
            },
            Refusal::NotFound => NOT_FOUND,
            Refusal::Invalid { field, message } => invalid(field, message),
        }
    }
}

impl From<Refused> for Error {
    fn from(refused: Refused) -> Self {
        let (code, message) = match refused {
            Refused::Future(file) => {
                return Self {
                    code: "folder_future",
                    ..invalid(
                        "path",
                        format!(
                            "The change time of {file} is in the future, so NeedHound could miss a later change. Check the clock of this computer, then save the file again."
                        ),
                    )
                };
            }
            Refused::NotAbsolute => (
                "folder_not_absolute",
                "Type the full path. It starts with a slash.",
            ),
            Refused::NotFound => ("folder_not_found", "There is no folder at this path."),
            Refused::Linked => (
                "folder_linked",
                "This path goes through a link. Type the real path of the folder.",
            ),
            Refused::Nested => (
                "folder_nested",
                "This folder is inside another Git repository or ignored folder. Choose the main project folder.",
            ),
            Refused::Excluded => (
                "folder_excluded",
                "This is a dependency or data folder. Choose the project folder that uses it.",
            ),
            Refused::Library => (
                "folder_library",
                "NeedHound keeps its own library in this folder. Choose another one.",
            ),
            Refused::Rules => (
                "folder_rules",
                "NeedHound could not read the ignore rules here, so it cannot tell what to leave out.",
            ),
            Refused::Changing => (
                "folder_changing",
                "Files in this folder kept changing for three seconds. Wait until the work there stops, then try again.",
            ),
            Refused::Unsupported => (
                "folder_unsupported",
                "NeedHound cannot open this folder, or its disk gives NeedHound no way to recognise the folder later.",
            ),
        };
        Self {
            code,
            field: Some("path"),
            ..INVALID.because(message)
        }
    }
}

impl From<github::Error> for Error {
    fn from(error: github::Error) -> Self {
        let (status, code, message) = match error {
            github::Error::NotPublic => (
                StatusCode::NOT_FOUND,
                "repository_not_public",
                "GitHub shows no public repository with this name. It may be private, renamed or removed.",
            ),
            github::Error::Limited => (
                StatusCode::TOO_MANY_REQUESTS,
                "github_limit",
                "GitHub refused more requests from this address for now. Try again later.",
            ),
            github::Error::Unavailable => (
                StatusCode::BAD_GATEWAY,
                "github_unavailable",
                "GitHub did not answer. Check your internet connection, then try again.",
            ),
            github::Error::Invalid => (
                StatusCode::BAD_GATEWAY,
                "github_invalid",
                "GitHub sent an answer that NeedHound cannot use, or its main branch has a name that NeedHound does not accept.",
            ),
        };
        self::error(status, code, message)
    }
}

impl From<anyhow::Error> for Error {
    fn from(error: anyhow::Error) -> Self {
        if let Some(refusal) = error.downcast_ref::<Refusal>() {
            return refusal.clone().into();
        }
        if let Some(refused) = error.downcast_ref::<Refused>() {
            return (*refused).into();
        }
        match error.downcast_ref::<rusqlite::Error>() {
            Some(rusqlite::Error::QueryReturnedNoRows) => STALE,
            Some(error) if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) => {
                DISK_FULL
            }
            _ => LOCAL,
        }
    }
}

pub(super) struct Input<T>(pub(super) T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Input<T> {
    type Rejection = Error;

    async fn from_request(request: Request, state: &S) -> Result<Self, Error> {
        match Json::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(JsonRejection::BytesRejection(BytesRejection::FailedToBufferBody(error)))
                if error.status() == StatusCode::PAYLOAD_TOO_LARGE =>
            {
                Err(TOO_LARGE)
            }
            Err(_) => Err(INVALID),
        }
    }
}
