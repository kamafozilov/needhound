pub mod demo;
mod library;
mod scan;
mod store;

pub use library::{Idea, Library, LocalResult, Outcome, Project, Scope};
pub use scan::{Idea as Recommendation, Record, Summary};
