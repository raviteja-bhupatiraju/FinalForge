# $NAME

Watches a folder and reports the files created, changed, renamed and
removed in it, using notify (the system's own change notifications: no
polling).

    cargo run                   (watches the project folder)
    cargo run -- C:\some\folder
    cargo test

Then change files there.  `describe` decides what is shown; a real tool
would act on the events instead (rebuild, sync, reload).
