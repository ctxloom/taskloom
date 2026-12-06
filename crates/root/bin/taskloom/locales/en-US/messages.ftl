# Messages for the binary's own errors. Each id is an error's code, the
# crate's name first; the variables are its args.

taskloom-unstamped = this binary carries no usable version stamp ("{ $stamp }"): it cannot say which build or commit is answering
taskloom-unstamped-fix = build it through the task runner (`just build`), whose build script stamps it with versionator

taskloom-previewed = changed nothing: this was a preview; to apply exactly this, run it again with --yes: { $apply_command }
