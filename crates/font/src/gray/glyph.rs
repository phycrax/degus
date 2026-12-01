use std::fmt;

/// Bits per pixel of a gray font's glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Depth {
    /// 16 levels, two pixels a byte: what DWIN's tools write by default.
    #[default]
    Four,
    /// 256 levels, a byte a pixel. Panels whose kernel reports DGUS 112
    /// draw nothing with such a font.
    Eight,
}

/// A gray glyph: coverage over the font's whole cell, and its width.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct GrayGlyph {
    /// The character's width in pixels. DWIN's tools give the width of the
    /// glyph's ink, which they move to the cell's left edge.
    pub width: u8,
    cell_width: u8,
    cell_height: u8,
    /// Row by row from the top: 0 is the background, 255 the text colour.
    coverage: Vec<u8>,
}

impl GrayGlyph {
    /// A blank glyph of width 0 for a `cell_width` × `cell_height` cell.
    pub fn new(cell_width: u8, cell_height: u8) -> Self {
        Self {
            width: 0,
            cell_width,
            cell_height,
            coverage: vec![0; usize::from(cell_width) * usize::from(cell_height)],
        }
    }

    /// A glyph of width `width` whose pixel `(x, y)` has coverage `f(x, y)`.
    pub fn from_fn(
        width: u8,
        cell_width: u8,
        cell_height: u8,
        mut f: impl FnMut(u8, u8) -> u8,
    ) -> Self {
        let coverage = (0..cell_height)
            .flat_map(|y| (0..cell_width).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        Self {
            width,
            cell_width,
            cell_height,
            coverage,
        }
    }

    pub fn cell_width(&self) -> u8 {
        self.cell_width
    }

    pub fn cell_height(&self) -> u8 {
        self.cell_height
    }

    /// The coverage of pixel `(x, y)`: 0 outside the cell.
    pub fn get(&self, x: u8, y: u8) -> u8 {
        if x < self.cell_width && y < self.cell_height {
            self.coverage[self.index(x, y)]
        } else {
            0
        }
    }

    /// Sets the coverage of pixel `(x, y)`.
    ///
    /// # Panics
    ///
    /// If `(x, y)` is outside the cell.
    pub fn set(&mut self, x: u8, y: u8, coverage: u8) {
        assert!(
            x < self.cell_width && y < self.cell_height,
            "pixel ({x}, {y}) is outside a {}x{} cell",
            self.cell_width,
            self.cell_height
        );
        let index = self.index(x, y);
        self.coverage[index] = coverage;
    }

    /// The coverage, row by row from the top.
    pub fn coverage(&self) -> &[u8] {
        &self.coverage
    }

    /// Whether no pixel is covered.
    pub fn is_blank(&self) -> bool {
        self.coverage.iter().all(|&c| c == 0)
    }

    fn index(&self, x: u8, y: u8) -> usize {
        usize::from(y) * usize::from(self.cell_width) + usize::from(x)
    }
}

/// `GrayGlyph(16x20, width 9)`; with `{:#?}`, also the pixels, from ` `
/// for none to `@` for full coverage.
impl fmt::Debug for GrayGlyph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "GrayGlyph({}x{}, width {})",
            self.cell_width, self.cell_height, self.width
        )?;
        if f.alternate() {
            const SHADES: &[u8] = b" .:-=+*#%@";
            for row in self.coverage.chunks(self.cell_width.max(1).into()) {
                f.write_str("\n|")?;
                for &c in row {
                    let shade = SHADES[usize::from(c) * (SHADES.len() - 1) / 255];
                    write!(f, "{}", char::from(shade))?;
                }
                f.write_str("|")?;
            }
        }
        Ok(())
    }
}

impl Depth {
    pub fn bits(self) -> u8 {
        match self {
            Depth::Four => 4,
            Depth::Eight => 8,
        }
    }

    /// Bytes a glyph `width` × `height` takes.
    pub(super) fn glyph_len(self, width: u8, height: u8) -> usize {
        let row = match self {
            Depth::Four => usize::from(width).div_ceil(2),
            Depth::Eight => usize::from(width),
        };
        row * usize::from(height)
    }

    /// The coverage of a pixel stored as `level`.
    pub(super) fn coverage(self, level: u8) -> u8 {
        match self {
            Depth::Four => level * 17,
            Depth::Eight => level,
        }
    }
}

pub(super) fn read_glyph(
    data: &[u8],
    width: u8,
    cell_width: u8,
    cell_height: u8,
    depth: Depth,
) -> GrayGlyph {
    let row = depth.glyph_len(cell_width, 1);
    GrayGlyph::from_fn(width, cell_width, cell_height, |x, y| {
        let line = &data[usize::from(y) * row..];
        let level = match depth {
            Depth::Four => {
                let byte = line[usize::from(x / 2)];
                if x % 2 == 0 { byte >> 4 } else { byte & 0x0F }
            }
            Depth::Eight => line[usize::from(x)],
        };
        depth.coverage(level)
    })
}

pub(super) fn write_glyph(bytes: &mut Vec<u8>, glyph: &GrayGlyph, depth: Depth) {
    for row in glyph.coverage.chunks(glyph.cell_width.max(1).into()) {
        match depth {
            Depth::Four => {
                for pair in row.chunks(2) {
                    let high = pair[0] >> 4;
                    let low = pair.get(1).map_or(0, |c| c >> 4);
                    bytes.push(high << 4 | low);
                }
            }
            Depth::Eight => bytes.extend_from_slice(row),
        }
    }
}
