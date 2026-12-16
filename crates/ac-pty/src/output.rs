// SPDX-License-Identifier: MIT
// Copyright (c) 2026 wuxiran and the CC-Panes contributors
// Adapted from cc-panes-core/src/services/terminal_output_cursor.rs at
// 2efa4adf61fd. AC uses per-PTY absolute offsets over raw bytes. See THIRD_PARTY.md.
use super::RAW_LIMIT;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Output {
    pub(super) bytes: VecDeque<u8>,
    pub(super) end: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct OutputWindow {
    /// Absolute position of the first returned byte in this terminal generation.
    pub start: u64,
    /// Exclusive end. Use this as the next cursor even on an empty read.
    pub end: u64,
    /// The requested offset was evicted or belongs to a different stream.
    pub gap: bool,
    pub bytes: Vec<u8>,
}

impl Output {
    pub(super) fn append(&mut self, data: &[u8]) {
        self.end += data.len() as u64;
        let keep = RAW_LIMIT.saturating_sub(data.len());
        self.bytes.drain(..self.bytes.len().saturating_sub(keep));
        self.bytes
            .extend(&data[data.len().saturating_sub(RAW_LIMIT)..]);
    }

    pub(super) fn since(&self, cursor: u64) -> OutputWindow {
        let first = self.end - self.bytes.len() as u64;
        let offset = cursor.checked_sub(first).filter(|_| cursor <= self.end);
        let skip = offset.unwrap_or_default();
        OutputWindow {
            start: first + skip,
            end: self.end,
            gap: offset.is_none(),
            bytes: self.bytes.range(skip as usize..).copied().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rolling_output_skips_overlap_and_preserves_binary_boundaries() {
        let mut out = Output::default();
        out.append(&vec![0; RAW_LIMIT]);
        let cursor = out.since(0).end;
        out.append(&[0x1b, 0xc2]);
        assert_eq!(out.since(cursor).bytes, [0x1b, 0xc2]);
        out.append(&[0xa2]);
        assert_eq!(out.since(cursor + 2).bytes, [0xa2]);
        assert!(!out.since(3).gap);
        assert!(out.since(2).gap);
        assert!(out.since(cursor + 4).gap);
        assert!(out.since(cursor + 3).bytes.is_empty());
        out.append(&vec![1; RAW_LIMIT + 12]);
        let reset = out.since(0);
        assert!(reset.gap);
        assert_eq!(reset.start, reset.end - RAW_LIMIT as u64);
        assert_eq!(reset.bytes, vec![1; RAW_LIMIT]);
    }
}
