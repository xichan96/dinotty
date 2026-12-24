//! Workflow runs and their collaboration sequence.
//!
//! The `/dinotty` skill attaches a run to a manager pane, records sequence
//! events, and creates worker tabs. The minimal sequence-diagram plugin reads
//! this manifest and focuses panes; run storage is file-backed per instance.

mod actors;
mod handlers;
mod router;
mod signal;
mod store;
mod types;

pub use handlers::{
    attach, delete_run, get_run, list_runs, run_action, sequence_add, worker_add,
    SEQUENCE_PLUGIN_ID,
};
pub use router::router;
pub(crate) use signal::dispatch_worker_signal;
pub use signal::{parse_osc_signal, post_signal, ReservedSignal, SignalKind, WorkerSignalRecord};
pub use store::WorkflowStore;
pub use types::{
    plugin_options, AttachRequest, AttachResponse, ManagerRef, RunActionRequest,
    SequenceAddRequest, SequenceAddResponse, SequenceEvent, WorkerAddRequest, WorkerAddResponse,
    WorkerRef, WorkflowRun, WorkflowRunSummary, WorkflowRunsResponse,
};

#[cfg(test)]
mod tests;
