use std::collections::BTreeMap;
use std::io::{self, Write};

use crate::number::NumberToken;
use crate::text;

#[derive(Debug)]
pub enum Node {
    Object(BTreeMap<String, Node>),
    Array(BTreeMap<u32, Node>),
    String(String),
    Number(NumberToken),
    Bool(bool),
    Null,
}

pub fn write_json<W: Write + ?Sized>(
    out: &mut W,
    root: &Node,
    compact: bool,
) -> io::Result<()> {
    write_node(out, root, 0, compact)?;
    out.write_all(b"\n")
}

fn write_node<W: Write + ?Sized>(
    out: &mut W,
    node: &Node,
    indent: usize,
    compact: bool,
) -> io::Result<()> {
    match node {
        Node::Object(children) => write_object(out, children, indent, compact),
        Node::Array(items) => write_array(out, items, indent, compact),
        Node::String(value) => write_quoted(out, value),
        Node::Number(number) => out.write_all(number.as_str().as_bytes()),
        Node::Bool(true) => out.write_all(b"true"),
        Node::Bool(false) => out.write_all(b"false"),
        Node::Null => out.write_all(b"null"),
    }
}

fn write_quoted<W: Write + ?Sized>(out: &mut W, value: &str) -> io::Result<()> {
    out.write_all(text::encode_json_string(value).as_bytes())
}

fn write_object<W: Write + ?Sized>(
    out: &mut W,
    children: &BTreeMap<String, Node>,
    indent: usize,
    compact: bool,
) -> io::Result<()> {
    if children.is_empty() {
        return out.write_all(b"{}");
    }
    out.write_all(if compact { b"{" } else { b"{\n" })?;
    for (position, (key, child)) in children.iter().enumerate() {
        if position != 0 {
            out.write_all(if compact { b"," } else { b",\n" })?;
        }
        if !compact {
            write_indent(out, indent + 1)?;
        }
        write_quoted(out, key)?;
        out.write_all(if compact { b":" } else { b": " })?;
        write_node(out, child, indent + 1, compact)?;
    }
    if !compact {
        out.write_all(b"\n")?;
        write_indent(out, indent)?;
    }
    out.write_all(b"}")
}

fn write_array<W: Write + ?Sized>(
    out: &mut W,
    items: &BTreeMap<u32, Node>,
    indent: usize,
    compact: bool,
) -> io::Result<()> {
    let length = items
        .keys()
        .next_back()
        .map(|index| u64::from(*index) + 1)
        .unwrap_or(0);
    if length == 0 {
        return out.write_all(b"[]");
    }
    let mut entries = items.iter();
    let mut current = entries.next();
    out.write_all(if compact { b"[" } else { b"[\n" })?;
    for position in 0..length {
        if position != 0 {
            out.write_all(if compact { b"," } else { b",\n" })?;
        }
        if !compact {
            write_indent(out, indent + 1)?;
        }
        if let Some((&index, child)) = current
            && u64::from(index) == position
        {
            write_node(out, child, indent + 1, compact)?;
            current = entries.next();
        } else {
            out.write_all(b"null")?;
        }
    }
    if !compact {
        out.write_all(b"\n")?;
        write_indent(out, indent)?;
    }
    out.write_all(b"]")
}

fn write_indent<W: Write + ?Sized>(out: &mut W, level: usize) -> io::Result<()> {
    const SPACES: [u8; 256] = [b' '; 256];
    let mut remaining = level.saturating_mul(2);
    while remaining > 0 {
        let chunk = remaining.min(SPACES.len());
        out.write_all(&SPACES[..chunk])?;
        remaining -= chunk;
    }
    Ok(())
}
