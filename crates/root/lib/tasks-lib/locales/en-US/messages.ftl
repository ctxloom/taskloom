# Messages for the crate's errors. Each id is an error's code without the
# crate's name, which the build prefixes (coded_diagnostic::build); the
# variables are its args.

relative-cwd = the working directory is not an absolute path: { $cwd }
migrate-no-home = there is no home to move the task lists from and to: set HOME, or TASKLOOM_HOME and --from
migrate-same-place = the place to move the task lists from is the place to move them to ({ $path }): TASKLOOM_HOME still names the older directory, so unset it or point it at the new one, or name the older directory with --from
migrate-failed = cannot move { $path }: { $ext_err_txt }
migrate-stores-differ = the list { $id } is at { $old } and at { $new }, and they differ: neither is changed; keep the one that is right and move the other aside by hand
migrate-exports-differ = the copy { $copy } exports differently from the list { $old }: it is not put in place, and the list is not changed
