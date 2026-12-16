use std::borrow::Cow;
use std::io::{self, Write};

use crate::path::{self, Path};
use crate::statement::{Rhs, write_assignment};
use crate::text::encode_json_string;
use crate::value::{Object, Value};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ObjectOrder {
    Sorted,
    Input,
}

fn sorted_entries(
    object: &Object,
) -> Vec<(bool, Cow<'_, str>, usize)> {
    let mut entries: Vec<(bool, Cow<'_, str>, usize)> = object
        .members
        .iter()
        .enumerate()
        .map(|(index, (key, _))| {
            if path::is_bare_key(key) {
                (false, Cow::Borrowed(key.as_str()), index)
            } else {
                (true, Cow::Owned(encode_json_string(key)), index)
            }
        })
        .collect();
    entries.sort_unstable_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.as_bytes().cmp(right.1.as_bytes()))
            .then_with(|| left.2.cmp(&right.2))
    });
    entries
}

fn invalid_index_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "array index exceeds 4294967295",
    )
}

fn write_child<W: Write + ?Sized>(
    out: &mut W,
    path: &mut Path,
    key: &str,
    value: &Value,
    order: ObjectOrder,
    colored: bool,
) -> io::Result<()> {
    path.push_key(key.to_owned());
    let result = write_node(out, path, value, order, colored);
    let _ = path.pop();
    result
}

fn write_array_children<W: Write + ?Sized>(
    out: &mut W,
    path: &mut Path,
    items: &[Value],
    order: ObjectOrder,
    colored: bool,
) -> io::Result<()> {
    for (position, child) in items.iter().enumerate() {
        let index = u32::try_from(position)
            .map_err(|_| invalid_index_error())?;
        path.push_index(index);
        let result = write_node(out, path, child, order, colored);
        let _ = path.pop();
        result?;
    }
    Ok(())
}

fn write_object_children<W: Write + ?Sized>(
    out: &mut W,
    path: &mut Path,
    object: &Object,
    order: ObjectOrder,
    colored: bool,
) -> io::Result<()> {
    match order {
        ObjectOrder::Input => {
            for (key, child) in &object.members {
                write_child(out, path, key, child, order, colored)?;
            }
        }
        ObjectOrder::Sorted => {
            for (_, _, index) in sorted_entries(object) {
                let (key, child) = &object.members[index];
                write_child(out, path, key, child, order, colored)?;
            }
        }
    }
    Ok(())
}

fn write_node<W: Write + ?Sized>(
    out: &mut W,
    path: &mut Path,
    value: &Value,
    order: ObjectOrder,
    colored: bool,
) -> io::Result<()> {
    match value {
        Value::Null => write_assignment(out, path, &Rhs::Null, colored),
        Value::Bool(value) => {
            write_assignment(out, path, &Rhs::Bool(*value), colored)
        }
        Value::Number(number) => {
            write_assignment(out, path, &Rhs::Number(number.clone()), colored)
        }
        Value::String(value) => {
            write_assignment(out, path, &Rhs::String(value.clone()), colored)
        }
        Value::Array(items) => {
            write_assignment(out, path, &Rhs::EmptyArray, colored)?;
            write_array_children(out, path, items, order, colored)
        }
        Value::Object(object) => {
            write_assignment(out, path, &Rhs::EmptyObject, colored)?;
            write_object_children(out, path, object, order, colored)
        }
    }
}

pub fn write_document<W: Write + ?Sized>(
    out: &mut W,
    value: &Value,
    order: ObjectOrder,
    colored: bool,
) -> io::Result<()> {
    let mut path = Path::new();
    write_node(out, &mut path, value, order, colored)
}

pub fn write_stream_header<W: Write + ?Sized>(
    out: &mut W,
    colored: bool,
) -> io::Result<()> {
    write_assignment(out, &Path::new(), &Rhs::EmptyArray, colored)
}

pub fn write_stream_item<W: Write + ?Sized>(
    out: &mut W,
    index: u32,
    value: &Value,
    order: ObjectOrder,
    colored: bool,
) -> io::Result<()> {
    let mut path = Path::new();
    path.push_index(index);
    write_node(out, &mut path, value, order, colored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(key: &str, value: Value) -> (String, Value) {
        (key.to_owned(), value)
    }

    fn render(value: &Value, order: ObjectOrder) -> String {
        let mut out = Vec::new();
        write_document(&mut out, value, order, false).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn writes_sorted_input_and_quoted_orders() {
        let value = Value::Object(Object {
            members: vec![
                member("z", Value::Null),
                member("a", Value::Array(vec![
                    Value::Object(Object {
                        members: vec![member(
                            "x.y",
                            Value::String("A\nB".to_owned()),
                        )],
                    }),
                    Value::Array(Vec::new()),
                ])),
                member("0", Value::Bool(false)),
            ],
        });
        assert_eq!(
            render(&value, ObjectOrder::Sorted),
            concat!(
                "json = {};\n",
                "json.a = [];\n",
                "json.a[0] = {};\n",
                "json.a[0][\"x.y\"] = \"A\\nB\";\n",
                "json.a[1] = [];\n",
                "json.z = null;\n",
                "json[\"0\"] = false;\n",
            )
        );
        assert!(render(&value, ObjectOrder::Input).starts_with("json = {};\njson.z"));

        let quoted = Value::Object(Object {
            members: vec![
                member("~", Value::Null),
                member("\t", Value::Null),
                member("!", Value::Null),
                member("", Value::Null),
            ],
        });
        assert_eq!(
            render(&quoted, ObjectOrder::Sorted),
            concat!(
                "json = {};\n",
                "json[\"!\"] = null;\n",
                "json[\"\"] = null;\n",
                "json[\"\\t\"] = null;\n",
                "json[\"~\"] = null;\n",
            )
        );
    }

    #[test]
    fn writes_array_indices_and_stream_items() {
        let value = Value::Array(vec![Value::Null; 12]);
        let lines: Vec<_> = render(&value, ObjectOrder::Sorted)
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 13);
        assert_eq!(lines[10], "json[9] = null;");
        assert_eq!(lines[12], "json[11] = null;");

        let mut out = Vec::new();
        write_stream_header(&mut out, false).unwrap();
        write_stream_item(
            &mut out,
            2,
            &Value::Array(vec![Value::Null, Value::Bool(true)]),
            ObjectOrder::Sorted,
            false,
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                "json = [];\n",
                "json[2] = [];\n",
                "json[2][0] = null;\n",
                "json[2][1] = true;\n",
            )
        );
    }
}
