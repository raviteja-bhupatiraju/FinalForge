//! $NAME: Breakout, made with macroquad.  Left/Right (or A/D) move the
//! paddle, Space launches the ball, R starts again, Esc quits.

use macroquad::prelude::*;

/// The playing field (the window's size).
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;
const PADDLE_SPEED: f32 = 520.0;
const BALL_RADIUS: f32 = 7.0;
const BALL_SPEED: f32 = 380.0;

/// The game: `update` moves it on, `draw` shows it.
struct Game {
    paddle: Rect,
    ball: Vec2,
    velocity: Vec2,
    launched: bool,
    bricks: Vec<(Rect, Color)>,
    score: u32,
    lives: u32,
}

impl Game {
    fn new() -> Game {
        let colors = [RED, ORANGE, YELLOW, GREEN, SKYBLUE, VIOLET];
        let (columns, w, h, gap) = (10, 72.0, 22.0, 6.0);
        let left = (WIDTH - columns as f32 * (w + gap) + gap) / 2.0;
        let mut bricks = Vec::new();
        for (row, color) in colors.into_iter().enumerate() {
            for column in 0..columns {
                bricks.push((Rect::new(left + column as f32 * (w + gap), 60.0 + row as f32 * (h + gap), w, h), color));
            }
        }
        let paddle = Rect::new((WIDTH - 110.0) / 2.0, HEIGHT - 40.0, 110.0, 14.0);
        Game { paddle, ball: Vec2::ZERO, velocity: Vec2::ZERO, launched: false, bricks, score: 0, lives: 3 }
    }

    fn over(&self) -> bool {
        self.lives == 0 || self.bricks.is_empty()
    }

    /// Moves everything on by `dt` seconds; `steer` is -1 (left) to 1
    /// (right), `launch` whether to launch the ball.
    fn update(&mut self, dt: f32, steer: f32, launch: bool) {
        if self.over() {
            return;
        }
        self.paddle.x = (self.paddle.x + steer * PADDLE_SPEED * dt).clamp(0.0, WIDTH - self.paddle.w);
        if !self.launched {
            self.ball = vec2(self.paddle.center().x, self.paddle.y - BALL_RADIUS - 1.0);
            if launch {
                self.launched = true;
                self.velocity = vec2(0.5, -1.0).normalize() * BALL_SPEED;
            }
            return;
        }
        self.ball += self.velocity * dt;
        if self.ball.x < BALL_RADIUS {
            self.ball.x = BALL_RADIUS;
            self.velocity.x = self.velocity.x.abs();
        }
        if self.ball.x > WIDTH - BALL_RADIUS {
            self.ball.x = WIDTH - BALL_RADIUS;
            self.velocity.x = -self.velocity.x.abs();
        }
        if self.ball.y < BALL_RADIUS {
            self.ball.y = BALL_RADIUS;
            self.velocity.y = self.velocity.y.abs();
        }
        if self.ball.y > HEIGHT + BALL_RADIUS {
            self.lives -= 1;
            self.launched = false;
            return;
        }
        let ball = Rect::new(self.ball.x - BALL_RADIUS, self.ball.y - BALL_RADIUS, 2.0 * BALL_RADIUS, 2.0 * BALL_RADIUS);
        if self.velocity.y > 0.0 && ball.overlaps(&self.paddle) {
            // Where the ball meets the paddle sets the angle it leaves at.
            let offset = ((self.ball.x - self.paddle.center().x) / (self.paddle.w / 2.0)).clamp(-1.0, 1.0);
            self.velocity = vec2(offset * 0.8, -1.0).normalize() * self.velocity.length();
        }
        if let Some(i) = self.bricks.iter().position(|(r, _)| r.overlaps(&ball)) {
            let (brick, _) = self.bricks.swap_remove(i);
            // Off the side when it went in less far across than down.
            if let Some(o) = brick.intersect(ball) {
                if o.w < o.h {
                    self.velocity.x = -self.velocity.x;
                } else {
                    self.velocity.y = -self.velocity.y;
                }
            }
            self.velocity *= 1.02;
            self.score += 10;
        }
    }

    fn draw(&self) {
        clear_background(Color::from_rgba(20, 20, 32, 255));
        for (r, color) in &self.bricks {
            draw_rectangle(r.x, r.y, r.w, r.h, *color);
        }
        draw_rectangle(self.paddle.x, self.paddle.y, self.paddle.w, self.paddle.h, WHITE);
        if !self.over() {
            draw_circle(self.ball.x, self.ball.y, BALL_RADIUS, WHITE);
        }
        draw_text(&format!("Score {}   Lives {}", self.score, self.lives), 16.0, 32.0, 28.0, LIGHTGRAY);
        let message = if self.bricks.is_empty() {
            "You win!  R plays again"
        } else if self.lives == 0 {
            "Game over.  R plays again"
        } else if !self.launched {
            "Space launches the ball"
        } else {
            ""
        };
        if !message.is_empty() {
            let size = measure_text(message, None, 36, 1.0);
            draw_text(message, (WIDTH - size.width) / 2.0, HEIGHT / 2.0 + 60.0, 36.0, WHITE);
        }
    }
}

fn window() -> Conf {
    Conf { window_title: "$NAME".to_owned(), window_width: WIDTH as i32, window_height: HEIGHT as i32, window_resizable: false, ..Default::default() }
}

#[macroquad::main(window)]
async fn main() {
    let mut game = Game::new();
    loop {
        if is_key_pressed(KeyCode::Escape) {
            break;
        }
        if is_key_pressed(KeyCode::R) {
            game = Game::new();
        }
        let left = is_key_down(KeyCode::Left) || is_key_down(KeyCode::A);
        let right = is_key_down(KeyCode::Right) || is_key_down(KeyCode::D);
        let steer = right as i32 as f32 - left as i32 as f32;
        game.update(get_frame_time().min(1.0 / 30.0), steer, is_key_pressed(KeyCode::Space));
        game.draw();
        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn the_ball_waits_on_the_paddle_until_launched() {
        let mut game = Game::new();
        game.update(DT, 1.0, false);
        assert!(!game.launched);
        assert_eq!(game.ball.x, game.paddle.center().x);
        game.update(DT, 0.0, true);
        assert!(game.launched && game.velocity.y < 0.0);
    }

    #[test]
    fn hitting_a_brick_breaks_it() {
        let mut game = Game::new();
        let bricks = game.bricks.len();
        game.launched = true;
        // A brick of the bottom row, nothing below it.
        let target = game.bricks.last().unwrap().0;
        game.ball = vec2(target.center().x, target.bottom() + BALL_RADIUS + 1.0);
        game.velocity = vec2(0.0, -BALL_SPEED);
        for _ in 0..10 {
            game.update(DT, 0.0, false);
        }
        assert_eq!(game.bricks.len(), bricks - 1);
        assert_eq!(game.score, 10);
        assert!(game.velocity.y > 0.0, "it bounced back down");
    }

    #[test]
    fn missing_the_ball_costs_a_life() {
        let mut game = Game::new();
        game.launched = true;
        game.ball = vec2(20.0, HEIGHT - 5.0);
        game.velocity = vec2(0.0, BALL_SPEED);
        for _ in 0..30 {
            game.update(DT, 0.0, false);
        }
        assert_eq!(game.lives, 2);
        assert!(!game.launched);
    }
}
