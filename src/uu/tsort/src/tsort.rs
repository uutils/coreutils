// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore TAOCP indegree espidf
// spell-checker:ignore (libs) interner

mod error;
mod interner;
mod parser;

use clap::{Arg, ArgAction, Command};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::ops::Range;
use uucore::error::{FromIo, UError, UResult, USimpleError};
use uucore::quoting_style::{locale_aware_shell_escape, locale_aware_shell_escape_always};
use uucore::{format_usage, show, translate};

use crate::error::{Error, ReadError};
use crate::interner::{ByteInterner, Sym};

mod options {
    pub const FILE: &str = "file";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let mut inputs = matches
        .get_many::<OsString>(options::FILE)
        .into_iter()
        .flatten();

    let input = inputs.next().expect("default value should be set by clap");

    if let Some(extra) = inputs.next() {
        return Err(USimpleError::new(
            1,
            translate!(
                "tsort-error-extra-operand",
                "operand" => locale_aware_shell_escape_always(extra)
            ),
        ));
    }

    // Create the directed graph from pairs of tokens in the input data.
    let mut g = GraphBuilder::new(input.to_string_lossy().to_string());

    if input == "-" {
        #[cfg(not(windows))]
        let stdin = BufReader::new(uucore::io::RawReader(rustix::stdio::stdin()));
        #[cfg(windows)]
        let stdin = io::stdin().lock();
        process_input(stdin, &mut g)?;
    } else {
        let mut options: OpenOptions;
        // Windows and WASI do not report a directory as a read error.
        #[cfg(any(windows, target_os = "wasi"))]
        if std::path::Path::new(input).is_dir() {
            return Err(Error::Read(ReadError::IsDir(input.to_string_lossy().to_string())).into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_SEQUENTIAL_SCAN;
            // advise the OS we will access the data sequentially
            options = File::options()
                .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN)
                .clone();
        }
        #[cfg(not(windows))]
        {
            options = File::options();
        }
        let file = options
            .read(true)
            .open(input)
            .map_err_context(|| locale_aware_shell_escape(input))?;

        // advise the OS we will access the data sequentially
        #[cfg(not(any(
            windows,
            target_vendor = "apple",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly",
            target_os = "espidf",
            target_os = "haiku",
            target_os = "horizon",
            target_os = "redox",
            target_os = "solaris",
            target_os = "vita",
        )))]
        let _ = rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::Sequential);

        let reader = BufReader::new(file);
        process_input(reader, &mut g)?;
    }

    g.build().run_tsort()?;
    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("tsort")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("tsort"))
        .override_usage(format_usage(&translate!("tsort-usage")))
        .about(translate!("tsort-about"))
        .infer_long_args(true)
        // no-op flag, needed for POSIX compatibility.
        .arg(
            Arg::new("warn")
                .short('w')
                .action(ArgAction::SetTrue)
                .overrides_with("warn")
                .hide(true),
        )
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .value_parser(clap::value_parser!(OsString))
                .value_hint(clap::ValueHint::FilePath)
                .default_value("-")
                .num_args(1..)
                .action(ArgAction::Append),
        )
}

// Auxiliary struct, just for printing loop nodes via show! macro.
//
// Diagnostics go through Display, so invalid UTF-8 bytes are represented
// lossily here.
#[derive(Debug, thiserror::Error)]
#[error("{}", String::from_utf8_lossy(.0))]
struct LoopNode<'a>(&'a [u8]);

impl UError for Error {}
impl UError for LoopNode<'_> {}

fn process_input<R: BufRead>(reader: R, graph: &mut GraphBuilder) -> Result<(), Error> {
    let mut pending: Option<Sym> = None;

    // Input is considered to be in the format
    // From1 To1 From2 To2 ...
    // with tokens separated by whitespaces (<SPACE>, \t, or \n).
    //
    // Tokens are kept as raw bytes so invalid UTF-8 can be preserved.

    let result = parser::for_each_token(reader, |token| {
        let token_sym = graph.interner.get_or_intern(token);

        if let Some(from) = pending.take() {
            graph.add_edge(from, token_sym);
        } else {
            pending = Some(token_sym);
        }
    });

    if let Err(e) = result {
        if e.kind() == io::ErrorKind::IsADirectory {
            return Err(ReadError::IsDir(graph.name()).into());
        }
        return Err(ReadError::Io(graph.name(), e).into());
    }

    if pending.is_some() {
        return Err(ReadError::NumTokensOdd(graph.name()).into());
    }
    graph.interner.finish_interning();
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitedState {
    Unvisited,
    Opened,
    Closed,
}

#[derive(Default)]
struct NodeBuilder {
    successor_count: Sym,
    predecessor_count: Sym,
}

struct Node {
    successors: Range<Sym>,
    predecessor_count: Sym,
}

struct GraphBuilder {
    name: String,
    nodes: Vec<NodeBuilder>,
    edges: Vec<(Sym, Sym)>,
    interner: ByteInterner,
}

impl GraphBuilder {
    fn new(name: String) -> Self {
        Self {
            name,
            nodes: Vec::new(),
            edges: Vec::new(),
            interner: ByteInterner::default(),
        }
    }

    fn name(&self) -> String {
        self.name.clone()
    }

    fn build(self) -> Graph {
        let Self {
            name,
            nodes,
            edges,
            interner,
        } = self;

        let mut end = 0;
        let mut nodes: Vec<_> = nodes
            .into_iter()
            .map(|node| {
                let start = end;
                end += node.successor_count;
                Node {
                    successors: start..start,
                    predecessor_count: node.predecessor_count,
                }
            })
            .collect();

        let mut successors = vec![0; edges.len()];
        // Preserve input order within each node for cycle diagnostics.
        for (from, to) in edges {
            successors[nodes[from].successors.end] = to;
            nodes[from].successors.end += 1;
        }

        Graph {
            name,
            nodes,
            successors,
            interner,
        }
    }

    fn add_edge(&mut self, from: Sym, to: Sym) {
        let len = from.max(to) + 1;
        if self.nodes.len() < len {
            self.nodes.resize_with(len, NodeBuilder::default);
        }

        if from != to {
            self.edges.push((from, to));
            self.nodes[from].successor_count += 1;
            self.nodes[to].predecessor_count += 1;
        }
    }
}

struct Graph {
    name: String,
    nodes: Vec<Node>,
    successors: Vec<Sym>,
    interner: ByteInterner,
}

impl Graph {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn get_node_name(&self, node_sym: Sym) -> &[u8] {
        self.interner
            .resolve(node_sym)
            .expect("symbol should be interned")
    }

    fn remove_edge(&mut self, u: Sym, v: Sym) {
        let successors = &mut self.successors[self.nodes[u].successors.clone()];
        let index = successors
            .iter()
            .position(|&sym| sym == v)
            .expect("edge is part of the cycle");
        successors.copy_within(index + 1.., index);
        self.nodes[u].successors.end -= 1;
        self.nodes[v].predecessor_count -= 1;
    }

    /// Implementation of algorithm T from TAOCP (Don. Knuth), vol. 1.
    fn run_tsort(&mut self) -> Result<(), Error> {
        let mut independent_nodes_queue: VecDeque<Sym> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(sym, node)| {
                if node.predecessor_count == 0 {
                    Some(sym)
                } else {
                    None
                }
            })
            .collect();

        // Sort by name for deterministic output.
        independent_nodes_queue
            .make_contiguous()
            .sort_unstable_by(|a, b| self.get_node_name(*a).cmp(self.get_node_name(*b)));

        let mut out = BufWriter::new(io::stdout().lock());

        for _ in 0..self.nodes.len() {
            let v = self.find_next_node(&mut independent_nodes_queue);

            // Write the node exactly as it appeared in the input, followed by a newline
            out.write_all(self.get_node_name(v)).map_err(Error::Write)?;
            writeln!(out).map_err(Error::Write)?;

            for index in self.nodes[v].successors.clone().rev() {
                // we reverse to match GNU tsort order
                let successor_name = self.successors[index];
                let successor_node = &mut self.nodes[successor_name];

                successor_node.predecessor_count -= 1;

                if successor_node.predecessor_count == 0 {
                    independent_nodes_queue.push_back(successor_name);
                }
            }
        }

        out.flush().map_err(Error::Write)?;
        Ok(())
    }

    fn find_next_node(&mut self, frontier: &mut VecDeque<Sym>) -> Sym {
        // If there are no nodes of in-degree zero but there are still
        // un-visited nodes in the graph, then there must be a cycle.
        // We need to find the cycle, display it on stderr, and break it to go on.
        //
        // A cycle is guaranteed to be of length at least two. We break
        // the cycle by deleting an arbitrary edge (the first). That is
        // not necessarily the optimal thing, but it should be enough to
        // continue making progress in the graph traversal, and matches GNU tsort behavior.
        //
        // It is possible that deleting the edge does not actually
        // result in the target node having in-degree zero, so we repeat
        // the process until such a node appears.

        loop {
            match frontier.pop_front() {
                None => self.find_and_break_cycle(frontier),
                Some(v) => return v,
            }
        }
    }

    fn find_and_break_cycle(&mut self, frontier: &mut VecDeque<Sym>) {
        let cycle = self.detect_cycle();

        show!(Error::Loop(self.name()));

        for &sym in &cycle {
            show!(LoopNode(self.get_node_name(sym)));
        }

        let u = *cycle.last().expect("cycle must be non-empty");
        let v = cycle[0];

        self.remove_edge(u, v);

        if self.nodes[v].predecessor_count == 0 {
            frontier.push_back(v);
        }
    }

    fn detect_cycle(&self) -> Vec<Sym> {
        // The frontier is empty, so every remaining node has positive indegree.
        let mut nodes: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(sym, node)| (node.predecessor_count > 0).then_some(sym))
            .collect();

        // Sort by name for deterministic output.
        nodes.sort_unstable_by(|a, b| self.get_node_name(*a).cmp(self.get_node_name(*b)));

        let mut visited = vec![VisitedState::Unvisited; self.nodes.len()];
        let mut stack = Vec::with_capacity(nodes.len());

        for &node in &nodes {
            if self.dfs(node, &mut visited, &mut stack) {
                let (loop_entry, _) = stack.pop().expect("loop is not empty");

                return stack
                    .into_iter()
                    .map(|(node, _)| node)
                    .skip_while(|&node| node != loop_entry)
                    .collect();
            }
        }

        unreachable!("detect_cycle is expected to be called only on graphs with cycles");
    }

    fn dfs<'a>(
        &'a self,
        node: Sym,
        visited: &mut [VisitedState],
        stack: &mut Vec<(Sym, &'a [Sym])>,
    ) -> bool {
        if visited[node] == VisitedState::Closed {
            return false;
        }
        visited[node] = VisitedState::Opened;
        stack.push((node, &self.successors[self.nodes[node].successors.clone()]));

        while let Some((node, pending_successors)) = stack.pop() {
            let Some((&next_node, pending)) = pending_successors.split_first() else {
                // no more pending successors in the list -> close the node
                visited[node] = VisitedState::Closed;
                continue;
            };

            // schedule processing for the pending part of successors for this node
            stack.push((node, pending));

            match visited[next_node] {
                VisitedState::Unvisited => {
                    // first visit of the node
                    visited[next_node] = VisitedState::Opened;

                    stack.push((
                        next_node,
                        &self.successors[self.nodes[next_node].successors.clone()],
                    ));
                }

                VisitedState::Opened => {
                    // We have found a node that was already visited by another
                    // iteration => loop completed. The stack may contain
                    // unrelated nodes. This allows narrowing the loop down.
                    stack.push((next_node, &[]));
                    return true;
                }
                VisitedState::Closed => {}
            }
        }

        false
    }
}
