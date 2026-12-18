# $NAME

A picture editor for the command line, with the image crate.

    cargo run                                  (edits a generated sample)
    cargo run -- photo.jpg --fit 400 --grayscale -o small.png
    cargo run -- photo.jpg --blur 2.5 --rotate 90 --mirror
    cargo run -- --help
    cargo test

Only the PNG, JPEG, GIF and BMP formats are compiled in (Cargo.toml);
add others in the `image` features.
