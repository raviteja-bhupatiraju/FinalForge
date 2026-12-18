# $NAME

A desktop window made with egui on eframe: a to-do list with a filter and
a temperature converter.

    cargo run
    cargo test

egui redraws the window from the program's state every frame (`ui`);
there are no widget objects to keep in step.
