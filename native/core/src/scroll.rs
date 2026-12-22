//! Where items sit in the continuous view: one column of them, each as wide
//! as the column allows, one under another. An item's height is a guess
//! until its size is known, so sizes that arrive later move the items below.

use crate::sniff::Kind;
use crate::view::{MediaSize, Rect, Size};

/// Between items, and before the first and after the last.
const GAP: f64 = 8.0;
/// Heights guessed for an item as wide as the column.
const IMAGE_ASPECT: f64 = 1.42;
const VIDEO_ASPECT: f64 = 9.0 / 16.0;
/// How narrow the column gets, as a part of the view's width.
const MIN_COLUMN: f64 = 0.3;
/// The part of the view's height where the apps look for the current item.
const CURRENT_LINE: f64 = 0.4;

/// What stays where it is on screen when the layout changes: a line of an
/// item, `part` of the way down it and `offset` below the top of the view.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    index: usize,
    part: f64,
    offset: f64,
}

struct Item {
    kind: Kind,
    /// None until it is known.
    size: Option<Size>,
}

pub struct Scroll {
    items: Vec<Item>,
    view_width: f64,
    column: f64,
    media_size: MediaSize,
    /// The top of each item, and the end of the last one.
    tops: Vec<f64>,
}

impl Scroll {
    /// Each item is what it is, and its size if that is known already.
    pub fn new(items: impl Iterator<Item = (Kind, Option<Size>)>) -> Scroll {
        let mut scroll = Scroll {
            items: items.map(|(kind, size)| Item { kind, size }).collect(),
            view_width: 0.0,
            column: 1.0,
            media_size: MediaSize::NativeOrSmaller,
            tops: Vec::new(),
        };
        scroll.lay_out(0);
        scroll
    }

    /// `column` is the part of the view's width the column takes, up to 1.
    pub fn set_view(&mut self, width: f64, column: f64, media_size: MediaSize) {
        self.view_width = if width.is_finite() { width.max(0.0) } else { 0.0 };
        self.column = clamp_column(column);
        self.media_size = media_size;
        self.lay_out(0);
    }

    pub fn set_item_size(&mut self, index: usize, size: Size) {
        let usable = [size.width, size.height].into_iter().all(|side| side.is_finite() && side > 0.0);
        match self.items.get_mut(index) {
            Some(item) if usable && item.size != Some(size) => item.size = Some(size),
            _ => return,
        }
        self.lay_out(index);
    }

    fn item_size(&self, item: &Item) -> Size {
        let column = (self.view_width * self.column).floor().max(1.0);
        let guess = match item.kind {
            Kind::Image => IMAGE_ASPECT,
            Kind::Video => VIDEO_ASPECT,
        };
        let aspect = item.size.map_or(guess, |size| size.height / size.width);
        let width = match (item.size, self.media_size) {
            (Some(size), MediaSize::NativeOrSmaller) => column.min(size.width),
            _ => column,
        };
        Size { width: width.round(), height: (width * aspect).round().max(1.0) }
    }

    fn lay_out(&mut self, from: usize) {
        self.tops.truncate(from + 1);
        if self.tops.is_empty() {
            self.tops.push(GAP);
        }
        for index in from..self.items.len() {
            let bottom = self.tops[index] + self.item_size(&self.items[index]).height;
            self.tops.push(bottom + GAP);
        }
    }

    pub fn height(&self) -> f64 {
        *self.tops.last().unwrap_or(&GAP)
    }

    /// Where an item is, centred in the view's width. Empty out of range.
    pub fn item(&self, index: usize) -> Rect {
        let Some(item) = self.items.get(index) else {
            return Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
        };
        let Size { width, height } = self.item_size(item);
        Rect { x: ((self.view_width - width) / 2.0).round(), y: self.tops[index], width, height }
    }

    /// The item at `y`, counting the gap under it as part of it; the nearest
    /// one beyond either end. 0 if there are no items.
    pub fn item_at(&self, y: f64) -> usize {
        self.tops.partition_point(|&top| top <= y).saturating_sub(1).min(self.items.len().saturating_sub(1))
    }

    /// The place to hold in a view of that height, scrolled to `y`. It is in
    /// the current item, if any of it shows, so that stays on screen.
    pub fn hold(&self, y: f64, height: f64, current: usize) -> Place {
        let line = y + height * CURRENT_LINE;
        let shows = |item: &Rect| item.y < y + height && item.y + item.height > y;
        let index = if shows(&self.item(current)) { current } else { self.item_at(line) };
        let item = self.item(index);
        let line = line.max(item.y).min(item.y + item.height);
        Place { index, part: if item.height > 0.0 { (line - item.y) / item.height } else { 0.0 }, offset: line - y }
    }

    /// Where to scroll to for a place to be back where it was.
    pub fn held(&self, place: Place) -> f64 {
        let item = self.item(place.index);
        item.y + place.part * item.height - place.offset
    }
}

/// The column width after `steps` keyboard steps wider (narrower if
/// negative).
pub fn step_column(column: f64, steps: i32) -> f64 {
    zoom_column(column, crate::view::ZOOM_STEP.powi(steps))
}

/// The column width made `factor` times wider.
pub fn zoom_column(column: f64, factor: f64) -> f64 {
    clamp_column(clamp_column(column) * factor)
}

fn clamp_column(column: f64) -> f64 {
    if column.is_finite() {
        column.clamp(MIN_COLUMN, 1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: f64, height: f64) -> Size {
        Size { width, height }
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { x, y, width, height }
    }

    fn scroll() -> Scroll {
        let mut scroll = Scroll::new([Kind::Image, Kind::Video, Kind::Image].map(|kind| (kind, None)).into_iter());
        scroll.set_view(1000.0, 1.0, MediaSize::NativeOrSmaller);
        scroll
    }

    #[test]
    fn items_stack_with_guessed_heights_until_their_sizes_are_known() {
        let mut scroll = scroll();
        assert_eq!(scroll.item(0), rect(0.0, 8.0, 1000.0, 1420.0));
        assert_eq!(scroll.item(1), rect(0.0, 1436.0, 1000.0, 563.0));
        assert_eq!(scroll.height(), 1436.0 + 563.0 + 8.0 + 1420.0 + 8.0);
        scroll.set_item_size(0, size(2000.0, 1000.0));
        assert_eq!(scroll.item(0), rect(0.0, 8.0, 1000.0, 500.0));
        assert_eq!(scroll.item(1).y, 516.0);
    }

    #[test]
    fn small_items_grow_only_when_asked_to() {
        let mut scroll = scroll();
        scroll.set_item_size(0, size(400.0, 200.0));
        assert_eq!(scroll.item(0), rect(300.0, 8.0, 400.0, 200.0));
        scroll.set_view(1000.0, 1.0, MediaSize::FitWindow);
        assert_eq!(scroll.item(0), rect(0.0, 8.0, 1000.0, 500.0));
        scroll.set_view(1000.0, 0.5, MediaSize::FitWindow);
        assert_eq!(scroll.item(0), rect(250.0, 8.0, 500.0, 250.0));
    }

    #[test]
    fn finds_the_item_at_a_position() {
        let scroll = scroll();
        assert_eq!(scroll.item_at(-5.0), 0);
        assert_eq!(scroll.item_at(1435.0), 0);
        assert_eq!(scroll.item_at(1436.0), 1);
        assert_eq!(scroll.item_at(1e9), 2);
        assert_eq!(Scroll::new(std::iter::empty()).item_at(10.0), 0);
    }

    #[test]
    fn the_column_stays_within_its_limits() {
        assert_eq!(step_column(1.0, 1), 1.0);
        assert_eq!(step_column(1.0, -1), 1.0 / 1.35);
        assert_eq!(step_column(0.31, -1), 0.3);
    }

    #[test]
    fn the_current_item_stays_on_screen_in_a_wider_column() {
        let mut scroll = Scroll::new((0..9).map(|_| (Kind::Image, Some(size(3000.0, 2000.0)))));
        for y in [0.0, 240.0, 500.0, 700.0] {
            scroll.set_view(1200.0, 0.3, MediaSize::NativeOrSmaller);
            let current = scroll.item_at(y + 320.0);
            let place = scroll.hold(y, 800.0, current);
            assert!((scroll.held(place) - y).abs() < 1e-9);
            scroll.set_view(1200.0, 1.0, MediaSize::NativeOrSmaller);
            assert_eq!(scroll.item_at(scroll.held(place) + 320.0), current);
        }
        // Near an end it isn't at that line, but it still shows.
        scroll.set_view(1200.0, 0.3, MediaSize::NativeOrSmaller);
        let place = scroll.hold(0.0, 800.0, 0);
        scroll.set_view(1200.0, 1.0, MediaSize::NativeOrSmaller);
        let y = scroll.held(place).max(0.0);
        assert!(scroll.item(0).y + scroll.item(0).height > y + 200.0);
    }
}
