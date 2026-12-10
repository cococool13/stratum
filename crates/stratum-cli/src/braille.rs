//! Braille-dot area graphs: two dots across and four down per terminal cell.

/// Left and right dot columns, top to bottom.
const DOTS: [[u32; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

/// Draws the most recent `width * 2` values as a filled graph `height` rows tall,
/// scaled to the largest value shown. Newest value sits at the right edge.
pub fn graph(values: &[f64], width: usize, height: usize) -> Vec<String> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let columns = width * 2;
    let shown = &values[values.len().saturating_sub(columns)..];
    let max = shown.iter().copied().fold(0.0_f64, f64::max);
    let dot_rows = height * 4;
    let mut heights = vec![0usize; columns];
    let offset = columns - shown.len();
    for (i, v) in shown.iter().enumerate() {
        if max > 0.0 && *v > 0.0 {
            let h = ((v / max) * dot_rows as f64).round() as usize;
            heights[offset + i] = h.clamp(1, dot_rows);
        }
    }
    (0..height)
        .map(|row| {
            (0..width)
                .map(|cell| {
                    let mut bits = 0u32;
                    for (side, dots) in DOTS.iter().enumerate() {
                        let h = heights[cell * 2 + side];
                        for (dot, bit) in dots.iter().enumerate() {
                            // Dot rows count from the top of the whole graph.
                            let from_bottom = dot_rows - (row * 4 + dot);
                            if h >= from_bottom {
                                bits |= bit;
                            }
                        }
                    }
                    char::from_u32(0x2800 + bits).unwrap_or(' ')
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_scale_value_fills_its_column() {
        let rows = graph(&[1.0, 1.0], 1, 1);
        assert_eq!(rows, vec!["⣿".to_string()]);
    }

    #[test]
    fn half_scale_fills_the_lower_half() {
        let rows = graph(&[1.0, 2.0], 1, 1);
        // Left column half height (dots 3 and 7), right column full.
        assert_eq!(rows, vec!["⣼".to_string()]);
    }

    #[test]
    fn graph_is_right_aligned_and_sized() {
        let rows = graph(&[3.0], 4, 2);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.chars().count() == 4));
        assert!(rows[0].starts_with("⠀⠀⠀"));
        assert_ne!(rows[1].chars().last(), Some('⠀'));
    }

    #[test]
    fn empty_input_draws_blank_cells() {
        assert_eq!(graph(&[], 2, 1), vec!["⠀⠀".to_string()]);
    }
}
