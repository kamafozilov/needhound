pub mod demo;
mod library;
mod scan;
mod store;

pub use library::discover;
pub use library::validate_text;
pub use library::{Change, GitHubRevision, Idea, Library, LocalResult, Outcome, Project, Scope};
pub use library::{EvidenceNote, IdeaReview, IdeaTarget};
pub use scan::{Idea as Recommendation, Record, Summary};
