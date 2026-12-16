//! Box drawing and block elements, drawn to the cell's size: a font's glyphs need not fill the cell,
//! which leaves seams between neighbours. Dashed lines and diagonals are still the font's.

/// The weights of the arms from the middle to the left, right, top and bottom edge, a digit each
/// (0 none, 1 light, 2 heavy, 3 double), for U+2500 to U+257F. Empty: the font's.
#[rustfmt::skip]
const LINES: [&str; 128] = [
    "1100", "2200", "0011", "0022", "", "", "", "", "", "", "", "", "0101", "0201", "0102", "0202",
    "1001", "2001", "1002", "2002", "0110", "0210", "0120", "0220", "1010", "2010", "1020", "2020", "0111", "0211", "0121", "0112",
    "0122", "0221", "0212", "0222", "1011", "2011", "1021", "1012", "1022", "2021", "2012", "2022", "1101", "2101", "1201", "2201",
    "1102", "2102", "1202", "2202", "1110", "2110", "1210", "2210", "1120", "2120", "1220", "2220", "1111", "2111", "1211", "2211",
    "1121", "1112", "1122", "2121", "1221", "2112", "1212", "2221", "2212", "2122", "1222", "2222", "", "", "", "",
    "3300", "0033", "0301", "0103", "0303", "3001", "1003", "3003", "0310", "0130", "0330", "3010", "1030", "3030", "0311", "0133",
    "0333", "3011", "1033", "3033", "3301", "1103", "3303", "3310", "1130", "3330", "3311", "1133", "3333", "0101", "1001", "1010",
    "0110", "", "", "", "1000", "0010", "0100", "0001", "2000", "0020", "0200", "0002", "1200", "0012", "2100", "0021",
];

/// Coverage of a cell, a byte per pixel, row by row.
struct Mask {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Mask {
    /// Fills from `x.0` to `x.1` and `y.0` to `y.1`, as far as that is inside.
    fn fill(&mut self, x: (usize, usize), y: (usize, usize), value: u8) {
        for row in y.0..y.1.min(self.height) {
            for column in x.0..x.1.min(self.width) {
                self.pixels[row * self.width + column] = value;
            }
        }
    }
}

/// The mask of a character drawn here, `width` by `height` pixels, with light lines `light` thick.
/// Whether a character is in the range drawn here; the dashes and diagonals in it are the font's still.
pub(crate) fn covers(c: char) -> bool {
    ('\u{2500}'..='\u{259f}').contains(&c)
}

pub(crate) fn draw(c: char, width: usize, height: usize, light: usize) -> Option<Vec<u8>> {
    let mut mask = Mask { width, height, pixels: vec![0; width * height] };
    match u32::from(c) {
        code @ 0x256d..=0x2570 => arc(&mut mask, arms(code)?, light),
        code @ 0x2500..=0x257f => lines(&mut mask, arms(code)?, light),
        code @ 0x2580..=0x259f => block(&mut mask, code),
        _ => return None,
    }
    Some(mask.pixels)
}

fn arms(code: u32) -> Option<[u8; 4]> {
    let digits = LINES[(code - 0x2500) as usize].as_bytes();
    let digits: [u8; 4] = digits.try_into().ok()?;
    Some(digits.map(|d| d - b'0'))
}

/// How thick a line of a weight is across, a double one with its gap.
fn across(weight: u8, light: usize) -> usize {
    match weight {
        0 => 0,
        1 => light,
        2 => (2 * light).max(light + 1),
        _ => 3 * light,
    }
}

fn lines(mask: &mut Mask, [left, right, up, down]: [u8; 4], light: usize) {
    let (width, height) = (mask.width, mask.height);
    // The arms along x, then along y: the same rules with the axes exchanged.
    for (vertical, arms, crossing, length, other) in
        [(false, [left, right], [up, down], width, height), (true, [up, down], [left, right], height, width)]
    {
        // The band the crossing lines occupy along this axis.
        let span = across(crossing[0], light).max(across(crossing[1], light));
        let start = length.saturating_sub(span) / 2;
        for (end, &weight) in arms.iter().enumerate() {
            if weight == 0 {
                continue;
            }
            let thick = across(weight, light);
            let side = other.saturating_sub(thick) / 2;
            // The strokes across the arm, each with the side of it that it is on.
            let strokes: &[(usize, usize)] = if weight == 3 { &[(0, 0), (2 * light, 1)] } else { &[(0, 0)] };
            for &(offset, on) in strokes {
                let stops_short = if weight == 3 {
                    // A double line turns the corner: the stroke on the inside stops at the near one.
                    if crossing[on] == 3 { Some(true) } else { (crossing[1 - on] == 3).then_some(false) }
                } else {
                    // A single line ends on a double one that goes on both ways, unless it goes on too.
                    (crossing == [3, 3]).then_some(arms[1 - end] == 0)
                };
                // How far the arm reaches, counted as a position along the axis.
                let reach = match (stops_short, end) {
                    (Some(true), 0) => start + light,
                    (Some(true), _) => start + span - light,
                    (_, 0) => start + if span == 0 { thick.min(length) } else { span },
                    (_, _) => start,
                };
                // With nothing across, a half line ends in the middle.
                let reach = if span == 0 { length / 2 + usize::from(end == 0) * (length % 2) } else { reach };
                let along = if end == 0 { (0, reach) } else { (reach, length) };
                let thickness = if weight == 3 { light } else { thick };
                let beside = (side + offset, side + offset + thickness);
                if vertical {
                    mask.fill(beside, along, 255);
                } else {
                    mask.fill(along, beside, 255);
                }
            }
        }
    }
}

/// A rounded corner: a quarter circle between the middles of two edges, and straight to them.
fn arc(mask: &mut Mask, [_, right, _, down]: [u8; 4], light: usize) {
    let (width, height) = (mask.width, mask.height);
    let (x, y) = (width.saturating_sub(light) / 2, height.saturating_sub(light) / 2);
    let half = light as f32 / 2.0;
    let (cx, cy) = (x as f32 + half, y as f32 + half);
    let (sx, sy) = (if right > 0 { 1.0 } else { -1.0 }, if down > 0 { 1.0 } else { -1.0 });
    // A pixel short of the nearest edge, so that what meets the neighbour is straight.
    let radius = (cx.min(cy).min(width as f32 - cx).min(height as f32 - cy) - 1.0).max(half);
    let (ox, oy) = (cx + sx * radius, cy + sy * radius);
    for row in 0..height {
        for column in 0..width {
            let (dx, dy) = (column as f32 + 0.5 - ox, row as f32 + 0.5 - oy);
            if dx * sx <= 0.0 && dy * sy <= 0.0 {
                let coverage = (half + 0.5 - (dx.hypot(dy) - radius).abs()).clamp(0.0, 1.0);
                mask.pixels[row * width + column] = (coverage * 255.0).round() as u8;
            }
        }
    }
    // Where the circle ends, to the edge.
    let (end_x, end_y) = (ox.round() as usize, oy.round() as usize);
    mask.fill(if right > 0 { (end_x, width) } else { (0, end_x) }, (y, y + light), 255);
    mask.fill((x, x + light), if down > 0 { (end_y, height) } else { (0, end_y) }, 255);
}

fn block(mask: &mut Mask, code: u32) {
    let (width, height) = (mask.width, mask.height);
    let eighths = |length: usize, n: u32| (length * n as usize + 4) / 8;
    let (middle_x, middle_y) = (eighths(width, 4), height - eighths(height, 4));
    let (all_x, all_y) = ((0, width), (0, height));
    match code {
        0x2580 => mask.fill(all_x, (0, middle_y), 255),
        0x2581..=0x2588 => mask.fill(all_x, (height - eighths(height, code - 0x2580), height), 255),
        0x2589..=0x258f => mask.fill((0, eighths(width, 0x2590 - code)), all_y, 255),
        0x2590 => mask.fill((middle_x, width), all_y, 255),
        // The shades are even, so that they join as well.
        0x2591..=0x2593 => mask.fill(all_x, all_y, [64, 128, 192][(code - 0x2591) as usize]),
        0x2594 => mask.fill(all_x, (0, eighths(height, 1)), 255),
        0x2595 => mask.fill((width - eighths(width, 1), width), all_y, 255),
        _ => {
            // Which quarters: upper left 1, upper right 2, lower left 4, lower right 8.
            let quarters = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(code - 0x2596) as usize];
            let (left, right) = ((0, middle_x), (middle_x, width));
            let (top, bottom) = ((0, middle_y), (middle_y, height));
            for (bit, x, y) in [(1, left, top), (2, right, top), (4, left, bottom), (8, right, bottom)] {
                if quarters & bit != 0 {
                    mask.fill(x, y, 255);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Odd and even, narrow and large.
    const CELLS: [(usize, usize, usize); 4] = [(8, 17, 1), (9, 18, 1), (13, 27, 2), (20, 41, 3)];

    /// The pixels on the left, right, top and bottom edge.
    fn edges(mask: &[u8], width: usize, height: usize) -> [Vec<u8>; 4] {
        let column = |x: usize| (0..height).map(|y| mask[y * width + x]).collect();
        [column(0), column(width - 1), mask[..width].to_vec(), mask[(height - 1) * width..].to_vec()]
    }

    #[test]
    fn lines_meet_their_neighbours_at_every_edge() {
        for (width, height, light) in CELLS {
            let edge = |c, at: usize| edges(&draw(c, width, height, light).unwrap(), width, height)[at].clone();
            for code in 0x2500..=0x257f {
                let Some(arms) = arms(code) else { continue };
                let c = char::from_u32(code).unwrap();
                for (at, weight) in arms.into_iter().enumerate() {
                    // What the straight line of this weight shows at this edge.
                    let straight = ['─', '━', '═', '│', '┃', '║'];
                    let expected = match weight {
                        0 => vec![0; if at < 2 { height } else { width }],
                        _ => edge(straight[usize::from(weight - 1) + 3 * (at / 2)], at),
                    };
                    assert_eq!(edge(c, at), expected, "{c} edge {at} at {width}x{height}");
                }
            }
        }
    }

    #[test]
    fn blocks_fill_the_cell() {
        for (width, height, light) in CELLS {
            let mask = |c| draw(c, width, height, light).unwrap();
            assert!(mask('█').iter().all(|&p| p == 255));
            for (one, other) in [('▀', '▄'), ('▌', '▐'), ('▚', '▞')] {
                let both = mask(one).into_iter().zip(mask(other));
                assert!(both.into_iter().all(|(a, b)| u16::from(a) + u16::from(b) == 255), "{one}{other}");
            }
        }
    }

    #[test]
    fn double_corners_stay_hollow() {
        let mask = draw('╬', 9, 18, 1).unwrap();
        // The middle, between the four corners.
        assert_eq!(mask[8 * 9 + 4], 0);
        assert!(draw('a', 9, 18, 1).is_none() && draw('┄', 9, 18, 1).is_none());
    }
}
