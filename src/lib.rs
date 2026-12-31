pub mod budget;
pub mod chain;
pub mod chain_ledger;
pub mod check;
pub mod claudemd;
pub mod docs_index;
pub mod edges;
pub mod error;
pub mod headless;
pub mod markdown;
pub mod mcp;
pub mod metadata;
pub mod misses;
pub mod pipe_guard;
pub mod model;
pub mod procedure;
pub mod repeats;
pub mod route;
pub mod ratchet;
pub mod sessions;
pub mod usage;
pub mod whynot;
pub mod workflows;

// Re-export key types for downstream consumers
pub use check::{CheckConfig, CheckContext, Checker, FsSource, Report, SkillSource};
pub use error::{CheckKind, LintError, ParseCheckKindError};
pub use model::{SkillEntry, SkillFrontmatter, SkillMap, SkillMetadata};
