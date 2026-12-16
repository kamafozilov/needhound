pub mod demo;
mod library;
mod scan;
mod store;

pub use library::{Idea, Library, Project, Scope};
pub use scan::{Idea as Recommendation, Record, Summary};
