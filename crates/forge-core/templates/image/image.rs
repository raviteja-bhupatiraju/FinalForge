//! $NAME: edits a picture from the command line with the image crate.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use image::imageops::FilterType;
use image::{DynamicImage, Rgb, RgbImage};

/// Resizes, grays, blurs, turns or mirrors a picture (PNG, JPEG, GIF, BMP).
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// The picture to read; without one, a generated sample.
    input: Option<PathBuf>,
    /// Where to write the result (its extension picks the format).
    #[arg(short, long, default_value = "out.png")]
    output: PathBuf,
    /// Fits it within this many pixels across and down, keeping its shape.
    #[arg(long)]
    fit: Option<u32>,
    /// Makes it gray.
    #[arg(long)]
    grayscale: bool,
    /// Blurs it (a Gaussian blur of this sigma).
    #[arg(long)]
    blur: Option<f32>,
    /// Turns it clockwise.
    #[arg(long, value_parser = ["90", "180", "270"])]
    rotate: Option<String>,
    /// Flips it left to right.
    #[arg(long)]
    mirror: bool,
}

/// A colorful gradient, for trying it without a picture.
fn sample() -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(320, 200, |x, y| Rgb([(x * 255 / 320) as u8, (y * 255 / 200) as u8, 160])))
}

/// Applies what `args` asks for, in a fixed order.
fn edit(mut picture: DynamicImage, args: &Args) -> DynamicImage {
    if let Some(n) = args.fit {
        picture = picture.resize(n, n, FilterType::Lanczos3);
    }
    if args.grayscale {
        picture = picture.grayscale();
    }
    if let Some(sigma) = args.blur {
        picture = picture.blur(sigma);
    }
    match args.rotate.as_deref() {
        Some("90") => picture = picture.rotate90(),
        Some("180") => picture = picture.rotate180(),
        Some("270") => picture = picture.rotate270(),
        _ => {}
    }
    if args.mirror {
        picture = picture.fliph();
    }
    picture
}

fn main() -> Result<()> {
    let args = Args::parse();
    let picture = match &args.input {
        Some(path) => image::open(path).with_context(|| format!("reading {}", path.display()))?,
        None => {
            println!("No picture given, so a sample (`$NAME photo.jpg --fit 200 --grayscale`).");
            sample()
        }
    };
    let (w, h) = (picture.width(), picture.height());
    let result = edit(picture, &args);
    result.save(&args.output).with_context(|| format!("writing {}", args.output.display()))?;
    println!("{w}x{h} -> {}x{}: wrote {}", result.width(), result.height(), args.output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &[&str]) -> Args {
        Args::parse_from(std::iter::once("$NAME").chain(line.iter().copied()))
    }

    #[test]
    fn fit_keeps_the_shape() {
        let out = edit(sample(), &args(&["--fit", "160"]));
        assert_eq!((out.width(), out.height()), (160, 100));
    }

    #[test]
    fn rotate_turns_it() {
        let out = edit(sample(), &args(&["--rotate", "90"]));
        assert_eq!((out.width(), out.height()), (200, 320));
    }

    #[test]
    fn grayscale_is_grey() {
        let out = edit(sample(), &args(&["--grayscale"])).to_rgb8();
        assert!(out.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
    }

    #[test]
    fn a_bad_rotation_is_refused() {
        assert!(Args::try_parse_from(["$NAME", "--rotate", "45"]).is_err());
    }
}
