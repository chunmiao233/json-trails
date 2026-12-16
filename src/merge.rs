use std::collections::BTreeMap;
use std::io::{self, Write};

use crate::error::{DataError, Source};
use crate::path::{Path, PathSegment};
use crate::render::{self, Node};
use crate::statement::{Rhs, Statement};

pub const MAX_CONTAINER_DEPTH: usize = 128;
pub const MAX_IMPLICIT_NULLS: u64 = 1_000_000;

type Check = Result<(), DataError>;

#[derive(Debug)]
pub struct MergeTree {
    root: Node,
    assignments: u64,
}

impl MergeTree {
    pub fn new() -> Self {
        Self {
            root: Node::Null,
            assignments: 0,
        }
    }

    pub fn apply_statement(&mut self, stmt: &Statement, source: &Source, line: u64) -> Check {
        let ctx = Context {
            statement: stmt,
            source,
            line,
        };
        apply_at(&mut self.root, stmt.path.segments(), 0, &ctx)?;
        self.assignments = self.assignments.saturating_add(1);
        Ok(())
    }

    pub fn validate_eof(&self, source: &Source, line: u64, column: u64) -> Check {
        if self.assignments == 0 {
            return Err(DataError::new(
                source.clone(),
                line,
                column,
                "no assignments found",
                "provide at least one assignment line such as 'json = null;'",
            ));
        }
        let mut total = 0_u64;
        if count_nulls(&self.root, &mut total) {
            return Ok(());
        }
        Err(DataError::limit(
            source.clone(),
            line,
            column,
            "too many implicit null array slots",
            MAX_IMPLICIT_NULLS,
            "implicit null array slots",
            "assign the omitted array indices explicitly or reduce the array size",
        ))
    }

    pub fn write_json<W: Write + ?Sized>(&self, out: &mut W, compact: bool) -> io::Result<()> {
        render::write_json(out, &self.root, compact)
    }
}

impl Default for MergeTree {
    fn default() -> Self {
        Self::new()
    }
}

struct Context<'a> {
    statement: &'a Statement,
    source: &'a Source,
    line: u64,
}

impl Context<'_> {
    fn conflict(&self, at: usize, old: &'static str, new: &'static str) -> DataError {
        let mut path = Path::new();
        for segment in self.statement.path.segments().iter().take(at) {
            path.push(segment.clone());
        }
        DataError::conflict(
            self.source.clone(),
            self.line,
            column(self.statement.conflict_offset(at)),
            path.to_string(),
            old,
            new,
            "remove the conflicting assignment or change the path to match the existing container",
        )
    }

    fn depth_limit(&self, at: usize) -> DataError {
        DataError::limit(
            self.source.clone(),
            self.line,
            column(self.statement.conflict_offset(at)),
            "container depth exceeds the limit",
            MAX_CONTAINER_DEPTH as u64,
            "containers",
            "reduce nesting to at most 128 containers",
        )
    }
}

fn column(offset: usize) -> u64 {
    u64::try_from(offset).unwrap_or(u64::MAX).saturating_add(1)
}

fn container_type(node: &Node) -> Option<&'static str> {
    match node {
        Node::Object(_) => Some("object"),
        Node::Array(_) => Some("array"),
        _ => None,
    }
}

fn apply_at(node: &mut Node, segs: &[PathSegment], at: usize, ctx: &Context<'_>) -> Check {
    if at == segs.len() {
        if matches!(&ctx.statement.rhs, Rhs::EmptyObject | Rhs::EmptyArray)
            && at >= MAX_CONTAINER_DEPTH
        {
            return Err(ctx.depth_limit(at));
        }
        return merge_rhs(node, ctx, at);
    }
    if at >= MAX_CONTAINER_DEPTH {
        return Err(ctx.depth_limit(at));
    }
    match (node, &segs[at]) {
        (Node::Object(children), PathSegment::Key(key)) => {
            let child = children.entry(key.clone()).or_insert(Node::Null);
            apply_at(child, segs, at + 1, ctx)
        }
        (Node::Array(items), PathSegment::Index(index)) => {
            let child = items.entry(*index).or_insert(Node::Null);
            apply_at(child, segs, at + 1, ctx)
        }
        (Node::Object(_), PathSegment::Index(_)) => Err(ctx.conflict(at, "object", "array")),
        (Node::Array(_), PathSegment::Key(_)) => Err(ctx.conflict(at, "array", "object")),
        (slot, seg) => {
            *slot = match seg {
                PathSegment::Key(_) => Node::Object(BTreeMap::new()),
                PathSegment::Index(_) => Node::Array(BTreeMap::new()),
            };
            apply_at(slot, segs, at, ctx)
        }
    }
}

fn merge_rhs(node: &mut Node, ctx: &Context<'_>, at: usize) -> Check {
    match &ctx.statement.rhs {
        Rhs::EmptyObject if matches!(&*node, Node::Object(_)) => Ok(()),
        Rhs::EmptyObject => replace(node, Node::Object(BTreeMap::new()), "object", ctx, at),
        Rhs::EmptyArray if matches!(&*node, Node::Array(_)) => Ok(()),
        Rhs::EmptyArray => replace(node, Node::Array(BTreeMap::new()), "array", ctx, at),
        Rhs::String(value) => replace(node, Node::String(value.clone()), "string", ctx, at),
        Rhs::Number(number) => replace(node, Node::Number(number.clone()), "number", ctx, at),
        Rhs::Bool(value) => replace(node, Node::Bool(*value), "boolean", ctx, at),
        Rhs::Null => replace(node, Node::Null, "null", ctx, at),
    }
}

fn replace(
    node: &mut Node,
    value: Node,
    kind: &'static str,
    ctx: &Context<'_>,
    at: usize,
) -> Check {
    if let Some(old) = container_type(node) {
        return Err(ctx.conflict(at, old, kind));
    }
    *node = value;
    Ok(())
}

fn count_nulls(node: &Node, total: &mut u64) -> bool {
    match node {
        Node::Object(children) => children.values().all(|child| count_nulls(child, total)),
        Node::Array(items) => {
            let length = items
                .keys()
                .next_back()
                .map(|index| u64::from(*index) + 1)
                .unwrap_or(0);
            let holes = length.saturating_sub(items.len() as u64);
            *total = total.saturating_add(holes);
            if *total > MAX_IMPLICIT_NULLS {
                return false;
            }
            items.values().all(|child| count_nulls(child, total))
        }
        _ => true,
    }
}
