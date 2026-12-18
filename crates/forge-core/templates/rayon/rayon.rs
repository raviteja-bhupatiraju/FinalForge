//! $NAME: data parallelism with rayon.  `into_par_iter` and
//! `par_chunks_mut` split the work across every core; the results are
//! the same as on one thread.

use std::time::Instant;

use rayon::prelude::*;

/// Whether `n` is prime (by trial division: slow on purpose).
fn is_prime(n: u64) -> bool {
    n >= 2 && (2..).take_while(|d| d * d <= n).all(|d| n % d != 0)
}

fn count_primes(limit: u64) -> usize {
    (0..limit).filter(|&n| is_prime(n)).count()
}

fn count_primes_parallel(limit: u64) -> usize {
    (0..limit).into_par_iter().filter(|&n| is_prime(n)).count()
}

/// How many steps the point takes to leave the Mandelbrot set (`max`
/// when it stays).
fn escape_time(cx: f64, cy: f64, max: u32) -> u32 {
    let (mut x, mut y) = (0.0f64, 0.0f64);
    for i in 0..max {
        if x * x + y * y > 4.0 {
            return i;
        }
        (x, y) = (x * x - y * y + cx, 2.0 * x * y + cy);
    }
    max
}

/// The Mandelbrot set as gray pixels, a row at a time in parallel.
fn mandelbrot(width: usize, height: usize, max: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height];
    pixels.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        for (x, pixel) in row.iter_mut().enumerate() {
            let cx = -2.2 + 3.2 * x as f64 / width as f64;
            let cy = -1.2 + 2.4 * y as f64 / height as f64;
            let n = escape_time(cx, cy, max);
            *pixel = if n == max { 0 } else { 255 - (n * 255 / max) as u8 };
        }
    });
    pixels
}

/// Runs `f`, printing how long it took.
fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = f();
    println!("{what:<26} {:>8.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    value
}

fn main() -> std::io::Result<()> {
    println!("rayon uses {} threads.", rayon::current_num_threads());
    let limit = 300_000;
    let one = timed("primes, one thread", || count_primes(limit));
    let all = timed("primes, every core", || count_primes_parallel(limit));
    assert_eq!(one, all);
    println!("{one} primes below {limit}.");

    let (w, h) = (1200, 900);
    let pixels = timed("Mandelbrot, every core", || mandelbrot(w, h, 400));
    // A PGM file: a short header and the gray bytes; most viewers open it.
    let mut file = format!("P5\n{w} {h}\n255\n").into_bytes();
    file.extend_from_slice(&pixels);
    std::fs::write("mandelbrot.pgm", file)?;
    println!("Wrote mandelbrot.pgm.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primes() {
        assert_eq!((0..20).filter(|&n| is_prime(n)).collect::<Vec<_>>(), [2, 3, 5, 7, 11, 13, 17, 19]);
        assert_eq!(count_primes_parallel(10_000), count_primes(10_000));
        assert_eq!(count_primes(10_000), 1229);
    }

    #[test]
    fn mandelbrot_points() {
        assert_eq!(escape_time(0.0, 0.0, 100), 100, "the origin stays");
        assert!(escape_time(2.0, 2.0, 100) < 3, "far points leave at once");
        assert_eq!(mandelbrot(40, 30, 50).len(), 1200);
    }
}
