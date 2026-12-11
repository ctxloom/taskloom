//! A project's store carried from an older build's format to this build's
//! (the crossing, store-export-import.plan.md's X2 for taskloom): the
//! older build's export landed in a fresh store beside the old one
//! (`state.db.crossing`), folded as the digest folds it, compared with the
//! older build's digest, and swapped in only when every stream agrees
//! (angzarr-store-transfer's `all_equal`: a stream that could not be
//! compared never counts). Anything short of that leaves the old store as
//! it was and removes the fresh one.

use std::future::Future;
use std::path::PathBuf;

use angzarr_embedded::Registry;
use ports::{FoldedStream, Project, Standing, StoreCrossing, TaskStores};

use crate::AppError;

/// What a crossing of a project's store came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Crossing {
    /// No database is there: nothing to cross.
    Absent,
    /// The store is of this build's format already: left as it is.
    Current,
    /// The store was carried across: the old one moved aside to `backup`,
    /// `records` records imported over `streams` streams.
    Crossed {
        backup: PathBuf,
        records: u64,
        streams: u64,
    },
}

/// The crossing, as a driving adapter calls it. The future is `Send`, as
/// [`crate::TaskService`]'s are.
pub trait CrossingService {
    /// The store of `project` carried to this build's format, its payloads
    /// decoded through `descriptors` (the app's encoded
    /// `FileDescriptorSet`s). Refused: a store whose older build's export
    /// or digest is not beside it (the store's refusal,
    /// [`AppError::Crossing`]), and one whose digests do not agree
    /// ([`AppError::DigestsDiffer`]), each left as it was.
    fn cross(
        &mut self,
        project: Project,
        descriptors: &[&[u8]],
    ) -> impl Future<Output = Result<Crossing, AppError>> + Send;
}

/// The name of the fresh store a crossing lands in, beside the old one.
const CROSSED: &str = "crossing";

/// [`CrossingService::cross`], over `stores`, folding under `registry`.
pub(crate) async fn cross<S: TaskStores + StoreCrossing>(
    stores: &mut S,
    registry: &Registry,
    project: &Project,
    descriptors: &[&[u8]],
) -> Result<Crossing, AppError> {
    let (export, digest) = match stores
        .standing(&project.store)
        .await
        .map_err(AppError::Crossing)?
    {
        Standing::Absent => return Ok(Crossing::Absent),
        Standing::Current => return Ok(Crossing::Current),
        Standing::Older { export, digest } => (export, digest),
    };
    let crossed = beside(project, CROSSED);
    let imported = stores
        .import(&export, &crossed, descriptors)
        .await
        .map_err(AppError::Crossing)?;
    let fresh = Project {
        store: crossed.clone(),
        ..project.clone()
    };
    let folded = fold_and_compare(
        stores,
        registry,
        &fresh,
        &digest,
        imported.from,
        descriptors,
    );
    let (compared, streams) = match folded.await {
        Ok(compared) => compared,
        Err(error) => return discarded(stores, &crossed, error).await,
    };
    if !compared.all_equal() {
        let differs = AppError::DigestsDiffer {
            store: project.store.display().to_string(),
            differ: compared.differ.len() as u64,
            not_compared: compared.not_compared.len() as u64,
        };
        return discarded(stores, &crossed, differs).await;
    }
    let backup = stores
        .swap(&project.store, &crossed)
        .await
        .map_err(AppError::Crossing)?;
    Ok(Crossing::Crossed {
        backup,
        records: imported.records,
        streams,
    })
}

/// The fresh store of `fresh` folded as the digest folds it, and compared
/// with the older build's `digest` (written at version `from`); and how
/// many streams it folded.
async fn fold_and_compare<S: TaskStores + StoreCrossing>(
    stores: &mut S,
    registry: &Registry,
    fresh: &Project,
    digest: &std::path::Path,
    from: u32,
    descriptors: &[&[u8]],
) -> Result<(ports::Compared, u64), AppError> {
    let folded: Vec<FoldedStream> = crate::digest::fold_store(stores, registry, fresh)
        .await?
        .into_iter()
        .map(|folded| FoldedStream {
            cover: folded.cover,
            head: folded.head,
            state: folded.state,
        })
        .collect();
    let compared = stores
        .compare(digest, from, &folded, descriptors)
        .await
        .map_err(AppError::Crossing)?;
    Ok((compared, folded.len() as u64))
}

/// `error`, once the fresh store at `crossed` is removed; a failure to
/// remove it is said instead, since the next crossing removes it anyway.
async fn discarded<S: StoreCrossing>(
    stores: &mut S,
    crossed: &std::path::Path,
    error: AppError,
) -> Result<Crossing, AppError> {
    stores.discard(crossed).await.map_err(AppError::Crossing)?;
    Err(error)
}

/// The file `name` beside the project's store: `<store>.<name>`.
fn beside(project: &Project, name: &str) -> PathBuf {
    let mut path = project.store.as_os_str().to_owned();
    path.push(".");
    path.push(name);
    PathBuf::from(path)
}

#[cfg(test)]
#[path = "crossing.test.rs"]
mod tests;
