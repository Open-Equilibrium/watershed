mod creation;
mod reclamation;
mod recovery;

use crate::runtime::{stage_results::reconcile_cleanup_failures, types::RuntimeError};

pub(super) use creation::conversation_candidate_is_occupied;
pub(crate) use creation::create_unpublished_productive_conversation_run_with_model_profile;
#[cfg(test)]
pub(crate) use creation::set_run_creation_stage_observer;
#[cfg(test)]
pub(crate) use creation::{
    create_conversation_run, create_conversation_run_with_model_profile,
    create_unpublished_productive_conversation_run, set_partial_run_cleanup_observer,
    set_productive_run_creation_observer,
};
pub(super) use reclamation::remove_unpublished_productive_run_marker;
pub(crate) use reclamation::{reclaim_productive_run_creation, reclaim_unpublished_productive_run};
#[cfg(test)]
pub(crate) use recovery::set_conversation_lifecycle_cleanup_observer;

pub(super) fn reconcile_releases(
    run: Result<(), RuntimeError>,
    conversation: Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    reconcile_release_results([run, conversation])
}

fn reconcile_release_results(
    results: impl IntoIterator<Item = Result<(), RuntimeError>>,
) -> Result<(), RuntimeError> {
    let failures = results
        .into_iter()
        .filter_map(Result::err)
        .collect::<Vec<_>>();
    reconcile_cleanup_failures(failures)
}
