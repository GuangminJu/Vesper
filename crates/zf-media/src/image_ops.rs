use std::path::Path;

use zf_core::{Error, Result};

pub fn resize_image(input: &Path, output: &Path, width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidRequest(
            "image dimensions must be positive".into(),
        ));
    }
    let image =
        image::open(input).map_err(|error| Error::Tool(format!("cannot open image: {error}")))?;
    let resized = image.resize_exact(width, height, image::imageops::FilterType::Triangle);
    resized
        .save(output)
        .map_err(|error| Error::Tool(format!("cannot save image: {error}")))
}

pub fn convert_image(input: &Path, output: &Path, format: image::ImageFormat) -> Result<()> {
    let image =
        image::open(input).map_err(|error| Error::Tool(format!("cannot open image: {error}")))?;
    image
        .save_with_format(output, format)
        .map_err(|error| Error::Tool(format!("cannot convert image: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_creates_expected_dimensions() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("input.png");
        let output = directory.path().join("output.png");
        image::RgbaImage::new(4, 4).save(&input).unwrap();
        resize_image(&input, &output, 2, 3).unwrap();
        let image = image::open(output).unwrap();
        assert_eq!((image.width(), image.height()), (2, 3));
    }
}
