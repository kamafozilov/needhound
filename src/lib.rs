pub mod demo;
mod library;
pub mod packet;

pub use library::discover;
#[doc(hidden)]
pub use library::old_records;
pub use library::schedule;
pub use library::{
    Change, Counts, Earlier, EvidenceNote, GapCheck, GitHubRevision, Idea, IdeaReview, IdeaTarget,
    Library, LogPlace, Place, Placement, Project, ProjectInput, ReadSource, Recorded, Refusal,
    Removal, Review, Seen, Settings, Source, Theme, check_field, check_line, validate_text,
};
pub use packet::{Recommendation, Record, Summary};
