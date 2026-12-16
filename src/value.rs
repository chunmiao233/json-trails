//! In-memory JSON value tree for one document.
//!
//! Object members remain in their original order, strings contain decoded
//! Unicode scalar values, and numbers retain their validated original token.

use crate::number::NumberToken;

/// A single JSON value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(NumberToken),
    String(String),
    Array(Vec<Value>),
    Object(Object),
}

/// A JSON object whose members retain their input order.
///
/// Decoders must reject duplicate decoded keys before constructing or extending
/// an object. Reverse merging constructs members in decoded-key order.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Object {
    /// Decoded key and value pairs in insertion order.
    pub members: Vec<(String, Value)>,
}
