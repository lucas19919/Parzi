//! The pages of a PDF as pictures, for agents that cannot open one
//! themselves: a scan or handwriting has no text to read.

use std::path::{Path, PathBuf};

/// The longer side of a page's picture, in pixels: small writing stays readable.
const LONG_SIDE: f32 = 1600.0;

/// Pages drawn into a folder.
pub struct Drawn {
    pub files: Vec<PathBuf>,
    /// How many pages the PDF has, when that is known.
    pub total: Option<u32>,
}

/// Which pages `spec` asks for ("3", "2-5", "1,4,6-8"), first to last, at
/// most `max` of them. Empty asks for the first ones.
pub fn wanted(spec: &str, max: usize) -> Result<Vec<u32>, String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Ok((1..=u32::try_from(max).unwrap_or(u32::MAX)).collect());
    }
    let bad = || format!("`{spec}` is not a list of pages; write it like 3, 2-5 or 1,4,6-8");
    let page = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(bad)
    };
    let mut out = std::collections::BTreeSet::new();
    for part in spec.split(',') {
        let (from, to) = match part.split_once('-') {
            Some((a, b)) => (page(a)?, page(b)?),
            None => (page(part)?, page(part)?),
        };
        if to < from {
            return Err(bad());
        }
        out.extend((from..=to).take(max));
    }
    Ok(out.into_iter().take(max).collect())
}

/// Draws the pages into `dir`. Blocks: run it off the async threads.
pub fn draw(pdf: &Path, pages: &[u32], dir: &Path) -> Result<Drawn, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let stem: String = pdf
        .file_stem()
        .map(|s| s.to_string_lossy().chars().take(60).collect())
        .unwrap_or_default();
    let tag = uuid::Uuid::new_v4().simple().to_string();
    let base = dir.join(format!("{stem}-{}", &tag[..6]));
    let base = base.to_string_lossy();
    engine::draw(pdf, pages, &|n| PathBuf::from(format!("{base}-p{n}.jpg")))
}

/// Windows draws PDFs itself.
#[cfg(windows)]
mod engine {
    use super::{Drawn, Path, PathBuf, LONG_SIDE};
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};

    pub fn draw(pdf: &Path, pages: &[u32], name: &dyn Fn(u32) -> PathBuf) -> Result<Drawn, String> {
        let bytes = std::fs::read(pdf).map_err(|e| format!("cannot read it: {e}"))?;
        let doc = open(&bytes).map_err(|e| {
            format!(
                "this PDF does not open (damaged, or locked with a password): {}",
                e.message()
            )
        })?;
        let total = doc.PageCount().map_err(|e| e.message())?;
        let mut files = vec![];
        for &n in pages.iter().filter(|n| **n <= total) {
            let jpeg = page(&doc, n - 1).map_err(|e| format!("page {n}: {}", e.message()))?;
            let to = name(n);
            std::fs::write(&to, jpeg).map_err(|e| format!("cannot save {}: {e}", to.display()))?;
            files.push(to);
        }
        Ok(Drawn {
            files,
            total: Some(total),
        })
    }

    fn open(bytes: &[u8]) -> windows::core::Result<PdfDocument> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.get()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        PdfDocument::LoadFromStreamAsync(&stream)?.get()
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn page(doc: &PdfDocument, index: u32) -> windows::core::Result<Vec<u8>> {
        let page = doc.GetPage(index)?;
        let size = page.Size()?;
        let grow = LONG_SIDE / size.Width.max(size.Height).max(1.0);
        let look = PdfPageRenderOptions::new()?;
        look.SetDestinationWidth((size.Width * grow).round().max(1.0) as u32)?;
        look.SetDestinationHeight((size.Height * grow).round().max(1.0) as u32)?;
        look.SetBitmapEncoderId(BitmapEncoder::JpegEncoderId()?)?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &look)?.get()?;
        let len = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(len)?.get()?;
        let mut out = vec![0; len as usize];
        reader.ReadBytes(&mut out)?;
        Ok(out)
    }
}

/// Elsewhere Poppler does, where it is installed.
#[cfg(not(windows))]
mod engine {
    use super::{Drawn, Path, PathBuf, LONG_SIDE};

    pub fn draw(pdf: &Path, pages: &[u32], name: &dyn Fn(u32) -> PathBuf) -> Result<Drawn, String> {
        let mut files = vec![];
        for &n in pages {
            let to = name(n);
            let page = n.to_string();
            let out = std::process::Command::new("pdftoppm")
                .args(["-jpeg", "-singlefile", "-scale-to", &LONG_SIDE.to_string()])
                .args(["-f", &page, "-l", &page])
                .arg(pdf)
                .arg(to.with_extension(""))
                .output()
                .map_err(|_| {
                    "drawing PDF pages needs Poppler's `pdftoppm`, which is not installed here"
                        .to_string()
                })?;
            if to.is_file() {
                files.push(to);
            } else if n == pages[0] {
                let why = String::from_utf8_lossy(&out.stderr);
                return Err(format!("this PDF does not open: {}", why.trim()));
            } else {
                break;
            }
        }
        Ok(Drawn { files, total: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF of two empty pages, 200 by 100 points.
    #[cfg(windows)]
    fn two_pages() -> Vec<u8> {
        let objects = [
            "<</Type/Catalog/Pages 2 0 R>>",
            "<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>",
        ];
        let mut out = String::from("%PDF-1.4\n");
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(out.len());
            out.push_str(&format!("{} 0 obj{o}endobj\n", i + 1));
        }
        let xref = out.len();
        out.push_str("xref\n0 5\n0000000000 65535 f \n");
        for a in at {
            out.push_str(&format!("{a:010} 00000 n \n"));
        }
        out.push_str(&format!(
            "trailer<</Size 5/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n"
        ));
        out.into_bytes()
    }

    #[test]
    fn pages_are_read_the_way_people_write_them() {
        assert_eq!(wanted("", 3).unwrap(), [1, 2, 3]);
        assert_eq!(wanted("4", 8).unwrap(), [4]);
        assert_eq!(wanted(" 6-8, 1 ", 8).unwrap(), [1, 6, 7, 8]);
        assert_eq!(wanted("1-4000000000", 2).unwrap(), [1, 2]);
        for bad in ["0", "x", "5-2", "1,,2"] {
            assert!(wanted(bad, 8).is_err(), "{bad}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_page_becomes_a_picture_and_a_page_past_the_end_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("two pages.pdf");
        std::fs::write(&pdf, two_pages()).unwrap();
        let got = draw(&pdf, &[2, 9], &dir.path().join("out")).unwrap();
        assert_eq!((got.files.len(), got.total), (1, Some(2)));
        let jpeg = std::fs::read(&got.files[0]).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]), "a JPEG");
        std::fs::write(&pdf, b"%PDF-1.4 nothing").unwrap();
        assert!(draw(&pdf, &[1], dir.path()).is_err());
    }
}
