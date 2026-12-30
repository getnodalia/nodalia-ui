//! Merged cells: rectangles of a grid shown and chosen as one cell.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::ops::{Range, RangeInclusive};

use super::{Grid, Signal, Size};

/// Keys of merged cells carry this bit, apart from those of rows.
const KEY: u64 = super::COVERED;

/// The first and last row and column of one merge.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Area {
    pub rows: (usize, usize),
    pub columns: (usize, usize),
}

impl Area {
    fn touches(&self, rows: (usize, usize), columns: (usize, usize)) -> bool {
        self.rows.0 <= rows.1
            && rows.0 <= self.rows.1
            && self.columns.0 <= columns.1
            && columns.0 <= self.columns.1
    }
}

/// The merges of a grid by first cell. None overlaps another.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Merges {
    by_start: BTreeMap<(usize, usize), Area>,
    /// The most rows below its first that any merge reaches, so a search can start there.
    tallest: usize,
}

impl Merges {
    fn overlapping(
        &self,
        rows: (usize, usize),
        columns: (usize, usize),
    ) -> impl Iterator<Item = &Area> {
        let from = rows.0.saturating_sub(self.tallest);
        self.by_start
            .range((from, 0)..=(rows.1, usize::MAX))
            .map(|(_, area)| area)
            .filter(move |area| area.touches(rows, columns))
    }

    pub(super) fn at(&self, row: usize, column: usize) -> Option<Area> {
        self.overlapping((row, row), (column, column))
            .next()
            .copied()
    }

    /// The merges with a cell among these rows and columns.
    pub(super) fn within(&self, rows: &Range<usize>, columns: &Range<usize>) -> Vec<Area> {
        if rows.is_empty() || columns.is_empty() {
            return Vec::new();
        }
        self.overlapping((rows.start, rows.end - 1), (columns.start, columns.end - 1))
            .copied()
            .collect()
    }

    /// The smallest rectangle around this one that cuts no merge.
    pub(super) fn around(&self, mut area: Area) -> Area {
        loop {
            let mut wider = area;
            for merge in self.overlapping(area.rows, area.columns) {
                wider.rows = (
                    wider.rows.0.min(merge.rows.0),
                    wider.rows.1.max(merge.rows.1),
                );
                wider.columns = (
                    wider.columns.0.min(merge.columns.0),
                    wider.columns.1.max(merge.columns.1),
                );
            }
            if wider.rows == area.rows && wider.columns == area.columns {
                return area;
            }
            area = wider;
        }
    }
}

pub(super) type Merged = Signal<Rc<Merges>>;

pub(super) fn key(row: usize, column: usize) -> u64 {
    KEY | ((row as u64) << 32) | column as u64
}

pub(super) fn anchor(key: u64) -> (usize, usize) {
    (((key & !KEY) >> 32) as usize, key as u32 as usize)
}

impl Grid {
    /// Show a rectangle of cells as one, built as its first cell. Returns false for a single
    /// cell, a rectangle outside the table or one that overlaps another merge.
    pub fn merge(&self, rows: RangeInclusive<usize>, columns: RangeInclusive<usize>) -> bool {
        let area = Area {
            rows: (*rows.start(), *rows.end()),
            columns: (*columns.start(), *columns.end()),
        };
        let single = area.rows.0 == area.rows.1 && area.columns.0 == area.columns.1;
        if single
            || area.rows.0 > area.rows.1
            || area.columns.0 > area.columns.1
            || area.rows.1 >= self.rows.len().min(i32::MAX as usize)
            || area.columns.1 >= self.columns.len().min(u32::MAX as usize)
        {
            return false;
        }
        let merges = self.merges.get();
        if merges.overlapping(area.rows, area.columns).next().is_some() {
            return false;
        }
        let mut merges = Merges::clone(&merges);
        merges.tallest = merges.tallest.max(area.rows.1 - area.rows.0);
        merges.by_start.insert((area.rows.0, area.columns.0), area);
        self.merges.set(Rc::new(merges));
        true
    }

    /// Split the merge that has this cell. Returns false when none does.
    pub fn unmerge(&self, row: usize, column: usize) -> bool {
        let merges = self.merges.get();
        let Some(area) = merges.at(row, column) else {
            return false;
        };
        let mut merges = Merges::clone(&merges);
        merges.by_start.remove(&(area.rows.0, area.columns.0));
        self.merges.set(Rc::new(merges));
        true
    }

    /// The rows and columns of the merge that has this cell.
    pub fn merged(
        &self,
        row: usize,
        column: usize,
    ) -> Option<(RangeInclusive<usize>, RangeInclusive<usize>)> {
        let area = self.merges.get().at(row, column)?;
        Some((area.rows.0..=area.rows.1, area.columns.0..=area.columns.1))
    }

    /// Left, top and size of a rectangle of cells, from the start of the table.
    pub(super) fn area(&self, area: &Area) -> (f64, f64, Size) {
        let span = |sizes: &super::RowHeights, (first, last): (usize, usize)| {
            let start = sizes.geometry(first).0;
            let (end, length) = sizes.geometry(last);
            (start, (end - start) as f32 + length)
        };
        let (left, width) = span(&self.columns, area.columns);
        let (top, height) = span(&self.rows, area.rows);
        (left, top, Size::new(width, height))
    }
}
