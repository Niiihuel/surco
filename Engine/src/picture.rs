//! A chosen picture, made upright for the cropper to show, and then the square of it that was chosen.

use image::{DynamicImage, ImageDecoder, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType};
use std::{fs, io, path::Path};
use surco_core::{Error, Result};

/// The longest side of what the cropper shows, and the side of what is uploaded.
const SHOWN: u32 = 2048;
const SENT: u32 = 1000;

fn wrong(error: impl std::fmt::Display) -> Error {
    Error::Data(format!("Cannot use this picture: {error}"))
}

/// `text` is a file, or a file and the `x`, `y` and side of a square of it, each in a line. Gives the JPEG it wrote.
pub fn prepare(directory: &Path, text: &str) -> Result<String> {
    let mut lines = text.lines();
    let file = lines.next().unwrap_or_default();
    let square: Vec<u32> = lines.map(|line| line.parse().map_err(wrong)).collect::<Result<_>>()?;
    let reader = ImageReader::open(file).and_then(|reader| reader.with_guessed_format()).map_err(wrong)?;
    let mut decoder = reader.into_decoder().map_err(wrong)?;
    // As a phone that was held sideways says to turn it.
    let orientation = decoder.orientation().map_err(wrong)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(wrong)?;
    picture.apply_orientation(orientation);
    let (name, picture) = match square[..] {
        [] if picture.width().max(picture.height()) > SHOWN => ("picture.jpg", picture.thumbnail(SHOWN, SHOWN)),
        [] => ("picture.jpg", picture),
        [x, y, side] if side > 0 && x.saturating_add(side) <= picture.width() && y.saturating_add(side) <= picture.height() => {
            ("cropped.jpg", picture.crop_imm(x, y, side, side).resize_exact(SENT, SENT, FilterType::CatmullRom))
        }
        _ => return Err(wrong("the square is not in it")),
    };
    let path = directory.join(name);
    let mut out = io::BufWriter::new(fs::File::create(&path).map_err(wrong)?);
    JpegEncoder::new_with_quality(&mut out, 90).encode_image(&picture.to_rgb8()).map_err(wrong)?;
    io::Write::flush(&mut out).map_err(wrong)?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_of_a_picture_is_cut_and_one_outside_is_not() {
        let directory = std::env::temp_dir().join(format!("surco-picture-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("source.png");
        image::RgbImage::new(3000, 1500).save(&source).unwrap();
        let shown = prepare(&directory, source.to_str().unwrap()).unwrap();
        assert_eq!(image::image_dimensions(&shown).unwrap(), (2048, 1024));
        let cut = prepare(&directory, &format!("{shown}\n1024\n0\n1024")).unwrap();
        assert_eq!(image::image_dimensions(cut).unwrap(), (SENT, SENT));
        assert!(prepare(&directory, &format!("{shown}\n1025\n0\n1024")).is_err());
        assert!(prepare(&directory, &format!("{shown}\n0\n0\n0")).is_err());
        fs::remove_dir_all(directory).unwrap();
    }
}
