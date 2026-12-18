# $NAME

Breakout, made with macroquad: a window, keyboard input and 2D drawing
with no other setup.

    cargo run
    cargo run --release     (smoother)
    cargo test

Left/Right or A/D move the paddle, Space launches the ball, R starts
again, Esc quits.  `Game::update` is the game logic, tested without a
window; `Game::draw` draws a frame.
