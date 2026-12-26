// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) INFTY MULT accum breakwords linebreak linebreaking linebreaks linelen maxlength minlength nchars ostream overlen parasplit plass posn powf punct signum slen sstart tabwidth tlen underlen winfo wlen wordlen

use std::io::{BufWriter, Stdout, Write};

use crate::FmtOptions;
use crate::parasplit::{Paragraph, WordInfo, compress_indent, split_words, tabbed_spacing};

struct BreakArgs<'a> {
    opts: &'a FmtOptions,
    indent: Vec<u8>,
    indent_len: usize,
    use_tabs: bool,
    ostream: &'a mut BufWriter<Stdout>,
    /// output column, used to expand the whitespace between words
    column: usize,
}

impl BreakArgs<'_> {
    /// Write a newline and add the indent.
    fn write_newline(&mut self) -> std::io::Result<()> {
        self.ostream.write_all(b"\n")?;
        self.ostream.write_all(&self.indent)?;
        self.column = self.indent_len;
        Ok(())
    }

    /// Once the input has used tabs, any gap can reach a tab stop after reflow.
    fn write_word(&mut self, word: &WordInfo, gap: usize) -> std::io::Result<()> {
        let target = self.column + gap;
        // Quick mode preserves tabs only in gaps that originally had one.
        let tabbed = if self.opts.quick {
            word.space_has_tab && !self.opts.uniform
        } else {
            self.use_tabs
        };
        let (tabs, spaces) = if tabbed && gap > 1 {
            tabbed_spacing(self.column, target, self.opts.tabwidth)
        } else {
            (0, gap)
        };
        for _ in 0..tabs {
            self.ostream.write_all(b"\t")?;
        }
        for _ in 0..spaces {
            self.ostream.write_all(b" ")?;
        }
        self.column = target + word.text.len();
        self.ostream.write_all(word.text)
    }
}

pub fn break_lines(
    mut para: Paragraph,
    opts: &FmtOptions,
    ostream: &mut BufWriter<Stdout>,
) -> std::io::Result<()> {
    let words = split_words(&para.lines, opts, para.mail_header);
    let mut words = words.as_slice();
    let quick = opts.quick || para.mail_header;
    let mut args = BreakArgs {
        opts,
        indent: para.indent_str,
        indent_len: para.indent_len,
        use_tabs: false,
        ostream,
        column: 0,
    };

    let mut previous_width = None;
    while let Some((first, rest)) = words.split_first() {
        let (count, has_tab) = if quick {
            (words.len(), para.tabs_after)
        } else {
            window(words, para.tabs_after)
        };
        if !args.use_tabs && (para.tabs_before || has_tab) {
            args.use_tabs = true;
            compress_indent(&mut args.indent, args.indent_len, opts.tabwidth);
            compress_indent(&mut para.init_str, para.init_len, opts.tabwidth);
        }
        if previous_width.is_none() {
            if opts.crown || opts.tagged {
                args.ostream.write_all(&para.init_str)?;
                args.column = para.init_len;
            } else if !para.mail_header {
                args.ostream.write_all(&args.indent)?;
                args.column = args.indent_len;
            }
            args.write_word(first, 0)?;
        }
        if quick {
            break_simple(rest, &mut args)?;
            break;
        }

        let lines = find_kp_breakpoints(words, count, &args, previous_width);
        let end = if count < words.len() {
            continuation(&lines)
        } else {
            count
        };
        let mut start = 0;
        while start < end {
            let line = lines[start];
            // Only the first word of the paragraph has already been written.
            if previous_width.is_some() {
                args.write_newline()?;
                args.write_word(&words[start], 0)?;
            }
            for word in &words[start + 1..line.end] {
                args.write_word(word, word.space_width)?;
            }
            previous_width = Some(line.width);
            start = line.end;
        }
        words = &words[start..];
    }
    ostream.write_all(b"\n")
}

/// Greedy wrapping for quick mode and mail headers.
fn break_simple(words: &[WordInfo], args: &mut BreakArgs) -> std::io::Result<()> {
    for word in words {
        let mut gap = word.space_width;
        if args.column + gap + word.text.len() > args.opts.width {
            args.write_newline()?;
            gap = 0;
        }
        args.write_word(word, gap)?;
    }
    Ok(())
}

// GNU fmt limits lookahead by both word count and non-whitespace bytes.
// The limits affect where even earlier lines break. Never split a long word.
fn window(words: &[WordInfo], tabs_at_end: bool) -> (usize, bool) {
    const MAX_WORDS: usize = 998;
    const MAX_BYTES: usize = 5000;
    let mut bytes = 0;
    let mut has_tab = false;
    for (i, word) in words.iter().enumerate() {
        has_tab |= word.space_has_tab;
        bytes += word.text.len();
        if bytes > MAX_BYTES {
            return (i.max(1), has_tab);
        }
        // At the word limit the next word and its trailing gap have
        // been read. Later tabs must not change already emitted lines.
        has_tab |= word.tab_after;
        if i == MAX_WORDS {
            return (i, has_tab);
        }
    }
    (words.len(), tabs_at_end)
}

#[derive(Clone, Copy, Default)]
struct LineBreak {
    /// Index of the first word on the next line.
    end: usize,
    width: usize,
    /// Cost of breaking here and formatting the rest of the paragraph.
    cost: f64,
    /// Width added by this word (including spaces) if the line continues.
    joined_width: usize,
}

// Count hundredths of a squared column so that adding fractional word
// penalties in a different order cannot change a tie. Use f64 for the
// range needed to square the length of an arbitrarily long word.
const COST_SCALE: usize = 100;

fn length_cost(width: usize, target: usize) -> f64 {
    (width.abs_diff(target) as f64).powi(2) * COST_SCALE as f64
}

// Reconsider the cheapest line with the next window. This usually keeps the
// last line, but a nearby sentence boundary can make a better stopping point.
// A small penalty per deferred line favors later breaks.
fn continuation(lines: &[LineBreak]) -> usize {
    const DEFERRED_LINE_COST: f64 = 9.0; // Hundredths of a squared column.
    let mut start = lines[0].end; // Always emit at least one line.
    let mut best = start;
    let mut cost = f64::INFINITY;
    while start < lines.len() {
        let line = lines[start];
        let suffix = lines.get(line.end).map_or(0.0, |next| next.cost);
        let candidate = line.cost - suffix;
        if candidate <= cost {
            best = start;
            cost = candidate;
        }
        cost += DEFERRED_LINE_COST;
        start = line.end;
    }
    best
}

// The weights are in squared columns, calibrated against GNU fmt output.
// A normal break costs as much as missing the goal by seven columns. Prefer
// sentence boundaries and avoid stranding a short word at either end.
fn break_cost(words: &[WordInfo], at: usize) -> f64 {
    let prev = &words[at - 1];
    let mut cost = 49 * COST_SCALE;
    if words[at].sentence_start {
        cost -= 25 * COST_SCALE;
    } else if prev.ends_punct {
        // A period followed by a single space often ends an abbreviation.
        cost += 3600 * COST_SCALE;
    } else if prev.text.last().is_some_and(u8::is_ascii_punctuation) {
        cost -= 16 * COST_SCALE;
    } else if at > 1 && prev.sentence_start {
        // A break before the first word in the window is already fixed.
        cost += 400 * COST_SCALE / (prev.text.len() + 2);
    }
    // Prefer to keep opening punctuation with the text that follows.
    let word = &words[at];
    if matches!(
        word.text.first(),
        Some(b'\0' | b'(' | b'[' | b'"' | b'\'' | b'`')
    ) {
        cost -= 16 * COST_SCALE;
    } else if at + 1 == words.len() || words[at + 1].sentence_start {
        cost += 225 * COST_SCALE / (word.text.len() + 2);
    }
    cost as f64
}

/// Work backwards, as in Knuth & Plass, “Breaking Paragraphs into Lines”.
/// Each candidate uses the chosen continuation's cost and next line width.
/// Keep the full slice for punctuation just beyond the window.
fn find_kp_breakpoints(
    words: &[WordInfo],
    count: usize,
    args: &BreakArgs,
    previous_width: Option<usize>,
) -> Vec<LineBreak> {
    let mut lines = vec![LineBreak::default(); count];
    let mut tail_width = 0;
    for start in (0..count).rev() {
        let word = &words[start];
        let mut width = if start == 0 && previous_width.is_none() {
            args.column
        } else {
            args.indent_len + word.text.len()
        };
        let mut best = LineBreak {
            end: count,
            width: width.saturating_add(tail_width),
            ..LineBreak::default()
        };
        // A final line is free unless it follows a line already written
        // in the previous window. Skip the search when the rest fits.
        let previous = previous_width.filter(|_| start == 0);
        if previous.is_some() || best.width > args.opts.width {
            best.cost = f64::INFINITY;
            // Each line takes at least one word, even if it is too wide.
            for end in start + 1..=count {
                let next = lines.get(end);
                let mut cost = 0.0;
                if let Some(next) = next {
                    cost = next.cost + length_cost(width, args.opts.goal);
                    if next.end < count {
                        // Prefer even lines, except at the end of the paragraph.
                        cost += length_cost(width, next.width) / 2.0;
                    }
                }
                if let Some(previous) = previous {
                    cost += length_cost(width, previous) / 2.0;
                }
                // Keep the earlier break on a tie.
                if cost < best.cost {
                    best.end = end;
                    best.width = width;
                    best.cost = cost;
                }
                let Some(next) = next else { break };
                width += next.joined_width;
                if width > args.opts.width {
                    break;
                }
            }
        }
        if start > 0 {
            best.joined_width = word.text.len() + word.space_width;
            tail_width = tail_width.saturating_add(best.joined_width);
            best.cost += break_cost(words, start);
        }
        lines[start] = best;
    }
    lines
}
