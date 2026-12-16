//! The link under the pointer: one a program declared (OSC 8), or an address written out in the text.
//! Opening it is the caller's business.

use ghostty_vt::{
    screen::CellWide,
    terminal::{Point, PointCoordinate},
};

use crate::Term;

/// What is taken for an address in plain text, and all that is handed on of a declared one: a link's
/// text need not say where it goes, so nothing that might run something.
const SCHEMES: [&str; 5] = ["https://", "http://", "ftp://", "file://", "mailto:"];
/// The longest declared address taken.
const LONGEST: usize = 4096;
/// Rows of one wrapped line looked through on each side of the pointer's.
const WRAPPED: u32 = 50;

/// The link the pointer is on.
#[derive(PartialEq, Eq)]
pub(crate) struct Link {
    pub uri: String,
    /// Where it shows: column and row of the view.
    pub cells: Vec<(u16, u16)>,
}

/// A cell of a line that may be wrapped over several rows, placed on the whole screen.
struct Spot {
    column: u16,
    row: u32,
    c: char,
    declared: Option<String>,
}

fn allowed(uri: &str) -> bool {
    SCHEMES.iter().any(|scheme| uri.starts_with(scheme))
}

/// The addresses written in a line, as ranges of its characters. Punctuation that ends a sentence and
/// brackets that close around an address are not part of it.
fn addresses(line: &[char]) -> Vec<std::ops::Range<usize>> {
    let ends = |c: char| c.is_whitespace() || c.is_control() || "<>\"'`{}|\\^".contains(c);
    let mut found = Vec::new();
    let mut start = 0;
    while start < line.len() {
        let rest = &line[start..];
        let Some(scheme) = SCHEMES.iter().find(|s| rest.len() > s.len() && s.chars().zip(rest).all(|(a, &b)| a == b))
        else {
            start += 1;
            continue;
        };
        let mut length = rest.iter().position(|&c| ends(c)).unwrap_or(rest.len());
        while let Some(&last) = rest[..length].last() {
            let count = |wanted| rest[..length].iter().filter(|&&c| c == wanted).count();
            let trailing = match last {
                '.' | ',' | ';' | ':' | '!' | '?' => true,
                ')' => count(')') > count('('),
                ']' => count(']') > count('['),
                _ => false,
            };
            if !trailing {
                break;
            }
            length -= 1;
        }
        if length > scheme.len() {
            found.push(start..start + length);
        }
        start += length.max(1);
    }
    found
}

impl Term {
    /// Finds the link under `at` (pixels from the top left), or none without a place; whether what
    /// is to be underlined changed. Ask again when the view or its text changes.
    pub fn hover(&mut self, at: Option<(f32, f32)>) -> bool {
        let link = at.and_then(|at| self.link(at).ok().flatten());
        let changed = link != self.link;
        self.link = link;
        changed
    }

    /// Where the link last found leads.
    pub fn hovered(&self) -> Option<&str> {
        self.link.as_ref().map(|link| link.uri.as_str())
    }

    fn link(&self, (x, y): (f32, f32)) -> ghostty_vt::error::Result<Option<Link>> {
        let (cols, rows) = (self.vt.cols()?, self.vt.rows()?);
        let (column, row) = (x / self.cell.0 as f32, y / self.cell.1 as f32);
        if x < 0.0 || y < 0.0 || column >= f32::from(cols) || row >= f32::from(rows) {
            return Ok(None);
        }
        // The line is followed past the edges of the view, so that no address is cut short.
        let top = self.vt.scrollbar()?.offset as u32;
        let (column, row) = (column as u16, top + row as u32);
        let at = |column, row| self.vt.grid_ref(Point::Screen(PointCoordinate { x: column, y: row }));

        let mut first = row;
        while first > 0 && row - first < WRAPPED && at(0, first)?.row()?.is_wrap_continuation()? {
            first -= 1;
        }
        let mut last = row;
        while last - row < WRAPPED && at(0, last)?.row()?.is_wrapped()? {
            last += 1;
        }

        let mut line = Vec::new();
        let mut pointed = None;
        let mut uri = vec![0; LONGEST];
        let mut chars = ['\0'; 16];
        for y in first..=last {
            for x in 0..cols {
                let cell = at(x, y)?;
                let wide = cell.cell()?.wide()?;
                if (x, y) == (column, row) {
                    // The second half of a wide character is the first's.
                    pointed = Some(line.len() - usize::from(wide == CellWide::SpacerTail && !line.is_empty()));
                }
                if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
                    continue;
                }
                let c = match cell.graphemes(&mut chars) {
                    Ok(1..) => chars[0],
                    _ => ' ',
                };
                let declared = match cell.hyperlink_uri(&mut uri) {
                    Ok(length @ 1..) => Some(String::from_utf8_lossy(&uri[..length]).into_owned()),
                    _ => None,
                };
                line.push(Spot { column: x, row: y, c, declared });
            }
        }
        let Some(pointed) = pointed.filter(|&at| at < line.len()) else { return Ok(None) };

        let found = match &line[pointed].declared {
            Some(uri) => {
                let same = |spot: &Spot| spot.declared.as_ref() == Some(uri);
                let start = line[..pointed].iter().rposition(|s| !same(s)).map_or(0, |at| at + 1);
                let end = line[pointed..].iter().position(|s| !same(s)).map_or(line.len(), |n| pointed + n);
                allowed(uri).then(|| (uri.clone(), start..end))
            }
            None => {
                let text: Vec<char> = line.iter().map(|spot| spot.c).collect();
                let range = addresses(&text).into_iter().find(|range| range.contains(&pointed));
                range.map(|range| (text[range.clone()].iter().collect(), range))
            }
        };
        Ok(found.map(|(uri, range)| Link {
            uri,
            cells: line[range]
                .iter()
                .filter_map(|spot| {
                    let row = u16::try_from(spot.row.checked_sub(top)?).ok().filter(|&row| row < rows)?;
                    Some((spot.column, row))
                })
                .collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(bytes: &str) -> Term {
        let mut term = Term::new(20, 4).unwrap();
        term.resize(20, 4, (10, 20)).unwrap();
        term.feed(bytes.as_bytes());
        term
    }

    /// The link under a cell.
    fn under(term: &mut Term, column: u16, row: u16) -> Option<&str> {
        term.hover(Some((f32::from(column) * 10.0 + 5.0, f32::from(row) * 20.0 + 10.0)));
        term.hovered()
    }

    #[test]
    fn addresses_end_before_the_sentence_does() {
        let found = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            addresses(&chars).into_iter().map(|r| chars[r].iter().collect::<String>()).collect::<Vec<_>>()
        };
        assert_eq!(found("see https://a.b/c, or (http://d.e/f_(g))."), ["https://a.b/c", "http://d.e/f_(g)"]);
        assert_eq!(found("<mailto:a@b.c> https:// xhttp:/no"), ["mailto:a@b.c"]);
    }

    #[test]
    fn a_wrapped_address_is_one_even_above_the_view() {
        let address = "https://example.com/a/long/way";
        let mut term = term(address);
        assert_eq!(under(&mut term, 2, 0), Some(address));
        assert_eq!(under(&mut term, 2, 1), Some(address));
        assert_eq!(term.link.as_ref().unwrap().cells.len(), address.len());
        assert_eq!(under(&mut term, 15, 1), None);
        // Its first row scrolls out.
        term.feed(b"\r\n\r\n\r\n");
        assert_eq!(under(&mut term, 2, 0), Some(address));
        assert_eq!(term.link.as_ref().unwrap().cells.len(), address.len() - 20);
    }

    #[test]
    fn a_declared_link_goes_where_it_says_unless_that_could_run_something() {
        let mut term = term("\x1b]8;;https://a.b\x07here\x1b]8;;\x07 \x1b]8;;run:rm\x07there\x1b]8;;\x07");
        assert_eq!(under(&mut term, 1, 0), Some("https://a.b"));
        assert_eq!(term.link.as_ref().unwrap().cells, [(0, 0), (1, 0), (2, 0), (3, 0)]);
        assert_eq!(under(&mut term, 4, 0), None);
        assert_eq!(under(&mut term, 6, 0), None);
    }
}
