//! The tasks use cases over taskloom's default adapters, wired in one
//! place: the composition root the `taskloom` binary, any server over it
//! (gRPC next) and ctxloom (by git dependency) all build from, so no
//! frontend wires an adapter of its own.
//!
//! [`Taskloom`] holds what the wiring reads from the process (HOME,
//! CTXLOOM_PROJECT_ID and the environment's variables as
//! given), the `--config-set` overrides bound once here,
//! and the one [`Fs`] every adapter is given, which holds the working
//! directory (or why there is none: then only what needs it fails).
//! It builds each use case only when asked, and building one does no I/O:
//! [`Taskloom::tasks`] for a command, [`Taskloom::importer`] for `import`
//! alone (no other use case can reach the JSONL task logs),
//! [`Taskloom::plans`] and [`Taskloom::projects`]. A use case that holds a
//! store is closed when the frontend is done with it ([`Close`]).
//!
//! What a frontend reads back is the application's own typed values (a
//! listing's reach, hidden counts and priority notes, a write's project,
//! a watch's changes), from the application crates, which a caller
//! depends on directly: this crate re-exports none of them, nor
//! presentation's catalog types, and adds no shape of its own, and none
//! of any one transport's. Rendering them is each frontend's, with the
//! catalog [`catalog`] assembles.

mod error;
mod migrate;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use angzarr_embedded::angzarr_ports::StoreError;
use file_system::{Fs, Os};
use harp_names::HarpNames;
use jsonl_task_log::JsonlTaskLogDir;
use os::Flavor;
use plan_files::FsPlanFiles;
use plans_application::{PlanService, ProjectTasks};
use project_registry::{Environment, ProjectRegistry};
use system::System;
use task_store_sqlite::SqliteStores;
use tasks_config::TaskloomConfig;

#[cfg(any(test, feature = "test-support"))]
pub use error::diagnostic_samples;
pub use error::{BuildError, MigrateError, EN_US};
pub use migrate::{Check, HomeMigration, Obstacle, Outcome, ProjectMove};

/// The tasks use cases (commands, queries, prune and watch) over the
/// default adapters: what a command, or one server call, runs on.
pub type Tasks = tasks_application::Service<
    ProjectRegistry<HarpNames>,
    SqliteStores,
    HarpNames,
    System,
    System,
    TaskloomConfig,
>;

/// The variable that names taskloom's own data directory (the one that
/// holds `projects/<id>/state.db`), as CARGO_HOME names `~/.cargo`. Unset,
/// the directory is `$HOME/.taskloom`.
pub const HOME_VARIABLE: &str = "TASKLOOM_HOME";

/// taskloom's data directory under the home.
const DATA_DIR: &str = ".taskloom";

/// ctxloom's, where taskloom's data was kept before it had one of its own.
const OLDER_DIR: &str = ".ctxloom";

/// The import of the JSONL task logs under HOME into each project's
/// store, the only use case that reads them.
pub type Import =
    tasks_application::Importer<ProjectRegistry<HarpNames>, SqliteStores, System, JsonlTaskLogDir>;

/// The plans use cases over the default adapters: the plan files on the
/// filesystem, the project's tasks and rules through the tasks use cases,
/// plan ids from harp, and the configuration that says where the plan
/// files are. Plans keep nothing in the store: they only read its rules.
pub type Plans = PlanService<FsPlanFiles, ProjectTasks<Tasks>, HarpNames, TaskloomConfig>;

/// The project use cases over the registry (surveying and changing it
/// mints nothing: no names) and the SQLite store's integrity check.
pub type Projects = project_application::Projects<ProjectRegistry<()>, SqliteStores>;

/// Use cases that hold a project's store, closed once a command is done
/// with them (ruling 131): the store held is closed and waited for, so
/// when this returns its file holds every commit, with no log beside it.
/// Dropped instead, the store's close is left to the driver's thread,
/// which a process that exits first never lets run. [`Projects`] holds
/// none: its check and export close the stores they open.
pub trait Close {
    /// Close the store held, if any, and wait for it.
    fn close(self) -> impl std::future::Future<Output = Result<(), StoreError>>;
}

impl Close for Tasks {
    async fn close(self) -> Result<(), StoreError> {
        self.stores.close().await
    }
}

impl Close for Import {
    async fn close(self) -> Result<(), StoreError> {
        self.stores.close().await
    }
}

impl Close for Plans {
    async fn close(self) -> Result<(), StoreError> {
        self.tasks.service.stores.close().await
    }
}

/// The app's encoded `FileDescriptorSet`s, the tasks' protos' with every
/// file it imports (plans are files: no proto of theirs is stored): what
/// `manage store export` and `manage store fold-digest` expand the stored
/// payloads and states through (store-export-import.plan.md, D3 (a)).
pub const DESCRIPTOR_SETS: &[&[u8]] = &[tasks_proto::FILE_DESCRIPTOR_SET];

/// The en-US catalog of every diagnostic the wiring can raise (its own,
/// the spec's for the framework's reason keys, which angzarr-embedded
/// codes its spec conditions under (decision 14.60),
/// angzarr-embedded's and the angzarr-ports errors it forwards,
/// angzarr-store-sqlite's, the use cases', every driven and platform
/// adapter's), then
/// `frontends'`, each frontend's own (the CLI's, watch's, ...),
/// which only the frontend knows. The types are presentation's, which a
/// caller depends on directly.
pub fn catalog(
    frontends: &[presentation::Source],
) -> Result<presentation::Catalog, presentation::CatalogError> {
    let mut sources = vec![
        EN_US,
        angzarr_embedded::angzarr_proto::REASONS_EN_US,
        angzarr_embedded::EN_US,
        angzarr_embedded::angzarr_ports::EN_US,
        angzarr_embedded::angzarr_store_sqlite::EN_US,
        angzarr_store_transfer::EN_US,
        angzarr_yaml::EN_US,
    ];
    sources.extend(tasks_application::CATALOGS);
    sources.extend(plans_application::CATALOGS);
    sources.extend([
        plan_files::EN_US,
        project_application::EN_US,
        file_lock::EN_US,
        file_system::EN_US,
        tidemark::EN_US,
        tidemark_files::EN_US,
        project_registry::EN_US,
        task_store_sqlite::EN_US,
        jsonl_task_log::EN_US,
        tasks_config::EN_US,
    ]);
    sources.extend_from_slice(frontends);
    presentation::Catalog::en_us(&sources)
}

/// The wiring: what the default adapters read from the process, the
/// overrides bound at composition, and the filesystem they all go
/// through. Cheap to clone; a clone shares the filesystem.
#[derive(Clone, Debug)]
pub struct Taskloom {
    /// The filesystem, and with it the working directory ([`Fs::cwd`]):
    /// its only holder.
    fs: Arc<dyn Fs>,
    /// HOME, TASKLOOM_HOME and CTXLOOM_PROJECT_ID, as the registry reads
    /// them.
    env: Environment,
    /// The environment's variables as given: the configuration's layer,
    /// read without loss.
    vars: Vec<(OsString, OsString)>,
    /// The `--config-set` overrides, applied last.
    config_set: Vec<String>,
    /// Where taskloom's data was kept before it had a directory of its own
    /// (`<home>/.ctxloom`, ctxloom's): what `manage migrate home` moves
    /// from unless told another. Never read by anything else.
    older: Option<PathBuf>,
}

impl Taskloom {
    /// The wiring as the process gives it: [`Builder::from_process`],
    /// built.
    pub fn from_process() -> Result<Taskloom, BuildError> {
        Builder::from_process().build()
    }

    /// The directory taskloom's data is kept in: [`HOME_VARIABLE`], else
    /// `<home>/.taskloom`; none where there is no home.
    pub fn data_dir(&self) -> Option<&Path> {
        self.env.data_dir.as_deref()
    }

    /// Where taskloom's data was kept before it had a directory of its
    /// own, ctxloom's `<home>/.ctxloom`, the home being HOME (the
    /// account's where HOME is unset), whatever [`HOME_VARIABLE`] says: a
    /// [`HOME_VARIABLE`] still at it is the same directory as this, and the
    /// move refuses it rather than take the old place for the new one.
    pub fn older_dir(&self) -> Option<&Path> {
        self.older.as_deref()
    }

    /// The filesystem every adapter is given.
    pub fn fs(&self) -> &Arc<dyn Fs> {
        &self.fs
    }

    /// The tasks use cases, configured from the work root's config (where
    /// there is a work root), the home's, the variables (the configuration
    /// reads the UTF-8 ones) and the overrides. Building them does no
    /// I/O: no project is resolved and no work root sought until a call
    /// needs one, so a command that needs neither (`version`, `loadout`)
    /// touches nothing, and runs with no working directory.
    pub fn tasks(&self) -> Tasks {
        tasks_application::Service::new(
            self.registry(HarpNames),
            SqliteStores::new(Arc::clone(&self.fs)),
            HarpNames,
            System,
            System,
        )
        .with_configuration(self.config())
    }

    /// The configuration, from the work root's config (where there is a
    /// work root), the home's, the variables (the configuration reads the
    /// UTF-8 ones) and the overrides. The work root is sought when the
    /// configuration is read, by a registry that mints nothing; with none
    /// (no working directory), the home's config alone, and the call that
    /// resolves a project says why.
    fn config(&self) -> TaskloomConfig {
        let finder = self.registry(());
        TaskloomConfig::finding_root(
            Arc::clone(&self.fs),
            self.env.home.clone(),
            move || finder.work_root().ok(),
            self.vars.clone(),
            self.config_set.clone(),
        )
    }

    /// The importer over the JSONL task logs under HOME
    /// (`~/.taskloom/tasks`), into the stores [`Taskloom::tasks`] reads.
    pub fn importer(&self) -> Import {
        tasks_application::Importer::new(
            self.registry(HarpNames),
            SqliteStores::new(Arc::clone(&self.fs)),
            System,
            JsonlTaskLogDir::in_data_dir(Arc::clone(&self.fs), self.env.data_dir.as_deref()),
        )
    }

    /// The plans use cases, reading the tasks and rules of `project` when
    /// one is pinned (else the work root's), the plan files wherever the
    /// configuration's `plan_roots` say (else the working directory's work
    /// root and its `.taskloom/plans`). Building them does no I/O, as
    /// [`Taskloom::tasks`]'s.
    pub fn plans(&self, project: Option<String>) -> Plans {
        let finder = self.registry(());
        let files = FsPlanFiles::finding_root(Arc::clone(&self.fs), move || {
            finder
                .work_root()
                .map_err(|e| coded_diagnostic::Report::of(&e))
        });
        PlanService::new(
            files,
            ProjectTasks::new(self.tasks(), project),
            HarpNames,
            self.config(),
        )
    }

    /// The project use cases.
    pub fn projects(&self) -> Projects {
        project_application::Projects::new(
            self.registry(()),
            SqliteStores::new(Arc::clone(&self.fs)),
        )
    }

    /// The project registry over the wiring's filesystem and environment,
    /// minting ids from `names`.
    fn registry<N>(&self, names: N) -> ProjectRegistry<N> {
        ProjectRegistry::new(Arc::clone(&self.fs), self.env.clone(), names)
    }
}

/// What [`Taskloom`] is built from. Nothing is read from the process but
/// by [`Builder::from_process`]; each setter overrides one thing.
///
/// The working directory has one holder, the filesystem: on the real one
/// ([`Builder::new`]) it is the directory that filesystem is made over;
/// on one given ([`Builder::on`]) it is that filesystem's own
/// ([`Fs::cwd`]). The builder keeps no copy, so the two cannot disagree.
#[derive(Clone, Debug)]
pub struct Builder {
    /// The filesystem, or the working directory to make the real one over.
    ground: Ground,
    home: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    older_dir: Option<PathBuf>,
    root: Option<PathBuf>,
    project_id: Option<String>,
    vars: Vec<(OsString, OsString)>,
    config_set: Vec<String>,
}

/// Where a [`Builder`]'s filesystem comes from.
#[derive(Clone, Debug)]
enum Ground {
    /// The real filesystem, over this working directory (refused at
    /// [`Builder::build`] unless absolute).
    Cwd(PathBuf),
    /// This filesystem, its working directory its own.
    Fs(Arc<dyn Fs>),
}

impl Builder {
    /// Wiring on the real filesystem over the working directory `cwd`,
    /// and nothing else: no home, no work root or project pinned, no
    /// variables, no overrides.
    pub fn new(cwd: impl Into<PathBuf>) -> Builder {
        Builder::over(Ground::Cwd(cwd.into()))
    }

    /// Wiring on the filesystem `fs`, in its working directory
    /// ([`Fs::cwd`], or none), and nothing else: no home, no work root or
    /// project pinned, no variables, no overrides.
    pub fn on(fs: Arc<dyn Fs>) -> Builder {
        Builder::over(Ground::Fs(fs))
    }

    fn over(ground: Ground) -> Builder {
        Builder {
            ground,
            home: None,
            data_dir: None,
            older_dir: None,
            root: None,
            project_id: None,
            vars: Vec::new(),
            config_set: Vec::new(),
        }
    }

    /// Wiring as the process gives it, as the binary runs: the real
    /// filesystem over the working directory (`Os::without_cwd` when it
    /// cannot be read: no fallback, and only what needs it fails), HOME,
    /// CTXLOOM_PROJECT_ID, and the variables as given. The work root is
    /// never read from a variable: it is the working directory's walk to
    /// `.git`, unless [`Builder::root`] names one.
    pub fn from_process() -> Builder {
        Builder::from_env(
            std::env::current_dir(),
            std::env::vars_os().collect(),
            os::host().user_home(),
        )
    }

    /// Wiring as a process with the working directory `cwd` (or why it
    /// cannot be read) and the variables `vars` would give it: what
    /// [`Builder::from_process`] reads, assembled.
    ///
    /// The data directory is [`HOME_VARIABLE`] when set non-empty, else
    /// `<home>/.taskloom`, the home being HOME (USERPROFILE on Windows),
    /// else `account`, the system's own answer ([`os::Os::user_home`]),
    /// used only where HOME itself is unset. A process whose HOME was
    /// moved (an agent's session home) finds its data through
    /// [`HOME_VARIABLE`], which the launch passes it.
    fn from_env(
        cwd: io::Result<PathBuf>,
        vars: Vec<(OsString, OsString)>,
        account: io::Result<PathBuf>,
    ) -> Builder {
        let ground = match cwd {
            Ok(cwd) => Ground::Cwd(cwd),
            Err(why) => Ground::Fs(Arc::new(Os::without_cwd(os::host(), why))),
        };
        let flavor = os::host().flavor();
        let var = |name: &str| var(flavor, &vars, name).cloned();
        let data_dir = var(HOME_VARIABLE)
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from);
        // The home the config is under (`<home>/.taskloom/config.yaml`):
        // the parent of TASKLOOM_HOME when it is given, so a relocated HOME
        // moves neither the data nor the config; else HOME (or USERPROFILE
        // on Windows, as Go's os.UserHomeDir), else the account's where HOME
        // is unset; set empty, unset.
        let process_home = var(flavor.home_var())
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .or_else(|| account.as_ref().ok().cloned());
        let home = data_dir
            .as_deref()
            .and_then(Path::parent)
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| {
                var(flavor.home_var())
                    .filter(|home| !home.is_empty())
                    .map(PathBuf::from)
            })
            .or_else(|| account.ok());
        Builder {
            home,
            data_dir,
            older_dir: process_home.map(|home| home.join(OLDER_DIR)),
            project_id: var("CTXLOOM_PROJECT_ID").and_then(|id| id.into_string().ok()),
            ..Builder::over(ground)
        }
        .vars(vars)
    }

    /// The data directory: where the registry, the stores and the JSONL
    /// task logs are, over the one [`Builder::home`] implies.
    pub fn data_dir(self, dir: impl Into<PathBuf>) -> Builder {
        Builder {
            data_dir: Some(dir.into()),
            ..self
        }
    }

    /// HOME: where the home's config is, and, unless [`Builder::data_dir`]
    /// names one, the data directory `<home>/.taskloom` (and the older one,
    /// `<home>/.ctxloom`, unless [`Builder::older_dir`] names one).
    pub fn home(self, home: impl Into<PathBuf>) -> Builder {
        Builder {
            home: Some(home.into()),
            ..self
        }
    }

    /// Where taskloom's data was kept before: see [`Taskloom::older_dir`].
    pub fn older_dir(self, dir: impl Into<PathBuf>) -> Builder {
        Builder {
            older_dir: Some(dir.into()),
            ..self
        }
    }

    /// The work root, overriding the search for `.git` from the working
    /// directory.
    pub fn root(self, root: impl Into<PathBuf>) -> Builder {
        Builder {
            root: Some(root.into()),
            ..self
        }
    }

    /// CTXLOOM_PROJECT_ID: the project, overriding the work root's (a
    /// request's own `project` still wins).
    pub fn project_id(self, id: impl Into<String>) -> Builder {
        Builder {
            project_id: Some(id.into()),
            ..self
        }
    }

    /// The environment's variables as given, replacing any given before:
    /// the configuration's layer (`TASKLOOM_CONFIG_<KEY>`, read where it
    /// is UTF-8).
    pub fn vars(self, vars: Vec<(OsString, OsString)>) -> Builder {
        Builder { vars, ..self }
    }

    /// The `--config-set` overrides (`<path>=<value>`), applied after
    /// every other layer, replacing any given before: bound once, here.
    pub fn config_set(self, overrides: Vec<String>) -> Builder {
        Builder {
            config_set: overrides,
            ..self
        }
    }

    /// The wiring. On the real filesystem ([`Builder::new`]), refused
    /// ([`BuildError::RelativeCwd`]) unless the working directory given is
    /// absolute. A filesystem with no working directory is not refused:
    /// resolving a project or a relative path fails then, in the call
    /// that needs it.
    pub fn build(self) -> Result<Taskloom, BuildError> {
        let fs: Arc<dyn Fs> = match self.ground {
            Ground::Cwd(cwd) => {
                Arc::new(
                    Os::new(os::host(), &cwd).map_err(|_| BuildError::RelativeCwd {
                        cwd: cwd.display().to_string(),
                    })?,
                )
            }
            Ground::Fs(fs) => fs,
        };
        let older = self
            .older_dir
            .or_else(|| self.home.as_ref().map(|h| h.join(OLDER_DIR)));
        let env = Environment {
            data_dir: self
                .data_dir
                .or_else(|| self.home.as_ref().map(|h| h.join(DATA_DIR))),
            home: self.home,
            root: self.root,
            project_id: self.project_id,
        };
        Ok(Taskloom {
            fs,
            env,
            vars: self.vars,
            config_set: self.config_set,
            older,
        })
    }
}

/// The variable `name` among `vars`, its name compared as `flavor`
/// compares names (in any case on Windows); one whose name is not UTF-8 is
/// no taskloom variable.
fn var<'a>(flavor: Flavor, vars: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsString> {
    let key = flavor.env_key(name);
    vars.iter()
        .find(|(n, _)| n.to_str().is_some_and(|n| flavor.env_key(n) == key))
        .map(|(_, value)| value)
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
