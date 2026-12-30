# Messages for the crate's errors. Each id is an error's code without the
# crate's name, which the build prefixes (coded_diagnostic::build); the
# variables are its args.

create-dir = cannot create the store's directory { $path }: { $ext_err_txt }
unplaced = cannot find where the store { $path } is on disk: { $ext_err_txt }
no-runtime = cannot start a runtime to check the store: { $ext_err_txt }
predates-embedded = the store { $path } predates angzarr-embedded: move it to { $backup } to start afresh
no-output = cannot write the store's export: { $ext_err_txt }
restrict = cannot make the store's { $path } private to its owner, so it is not opened: { $ext_err_txt }
held = the store's lock { $lock } is held by another taskloom ({ $holder }), which did not let go in time: wait for it, or stop it
lock = cannot take the store's lock { $path }: { $ext_err_txt }
needs-export = the store { $path } was written by an older taskloom, in a format this one cannot open: with that taskloom, write its export to { $export } (taskloom --project <id> manage store export) and its digest to { $digest } (taskloom --project <id> manage store fold-digest), then run taskloom manage store import
needs-import = the store { $path } was written by an older taskloom, and its export and digest are beside it: run taskloom manage store import to carry it to this one
backup-exists = cannot move the store { $path } aside to { $backup }: something is there already, and it is never overwritten
not-an-export = line { $line } of { $path } is not an older taskloom's { $kind } envelope
crossing = cannot read, move or remove { $path } while crossing: { $ext_err_txt }
moved = the list that was at { $path } moved to taskloom's own directory (~/.taskloom/projects): { $note } names where; point TASKLOOM_HOME at that directory, or use a taskloom that keeps its data there
in-use = the store { $path } is being written by something that does not take its lock, so it cannot be copied as committed: stop every taskloom and run it again
copy = cannot copy the store { $path } whole and verified: { $ext_err_txt }
