# Messages for the crate's errors. Each id is an error's code without the
# crate's name, which the build prefixes (coded_diagnostic::build); the
# variables are its args.

relative-cwd = the working directory is not an absolute path: { $cwd }
migrate-no-home = there is no home to move the task lists from and to: set HOME, or TASKLOOM_HOME and --from
migrate-same-place = the place to move the task lists from is the place to move them to ({ $path }): TASKLOOM_HOME still names the older directory, so unset it or point it at the new one, or name the older directory with --from
migrate-failed = cannot move { $path }: { $ext_err_txt }
migrate-no-source = the place to move from, { $path }, is not a directory holding projects: nothing is moved
migrate-conflict = the directory { $path } is registered for more than one project ({ $ids }): which is right is not for the move to decide; remove the entries that are wrong from the registry
migrate-link = { $path } is a link: it is not followed and not skipped, so the move waits; replace it by what it names, or remove it
migrate-bad-name = { $path } holds a list and its name is no project id: rename or remove it
migrate-unreadable = cannot read { $path }: { $ext_err_txt }
migrate-new-place-exists = { $path } is there already, and lists are still unmoved at the older place: only one place may be valid, so the move waits; look at what is there
migrate-both-lists = the project { $id } has a list at { $list } and one set aside at { $aside }: something made a list after the old one was set aside, and which is right is not for the move to decide. The files of both sets: { $files }. To keep the one set aside, which loses nothing: make the directory { $move_to }, move state.db, state.db-wal and state.db-shm (those that exist, all together) into it, leave the file set aside where it is, and run again. Never rename one to the other's name: a log beside a list is applied to it
migrate-several-lists = the project { $id } has more than one file set aside ({ $files }): which is the list is not for the move to decide; move the ones that are not into a directory of your own, together with their logs, and run again
migrate-not-whole = { $path } is no whole database ({ $why }): it is not moved as a list
migrate-no-list = the project { $id }: { $path } has what is left of a list ({ $what }) and no list to move: look at it
migrate-stray-list = a list was made at { $path } after the move: it is not in the new place; carry its tasks over with `taskloom tasks import` of that file (in the project, with --yes), then move it aside by hand
migrate-exports-differ = the copy { $copy } exports differently from the list { $old }: it is not put in place, and the list is not changed
migrate-both-registries = the registry is two files: { $file }, which an old build made after the registry was set aside, and { $aside }, the registry itself. Entries only the new one has: { $differing }. Nothing is decided and nothing is changed. To go on, which loses nothing: make the directory { $move_to }, move the first file into it, leave the second where it is, and run again; then in the directory of each project named above run `taskloom manage doctor repoint <id> --yes`, and where a task was added in a directory that had no marker also `taskloom tasks import <new id> --yes`
migrate-no-registry = lists are there and no registry at all in { $path }: no directory without a marker would find its project, so nothing is moved; restore the registry, or make an empty one on purpose
