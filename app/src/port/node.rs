//! The JSON value type: byte strings, 64-bit ints, floats
//! and raw numbers (an unquoted `JString` used when a number literal does not
//! fit `BiggestInt` or `parseFloat` rejects it).

use indexmap::IndexMap;

pub type Key = Vec<u8>;

#[derive(Clone, Debug)]
pub enum JsonNode {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// A quoted `JString`.
    Str(Vec<u8>),
    /// A `JString` with `isUnquoted`: printed without quotes.
    RawNumber(Vec<u8>),
    Array(Vec<JsonNode>),
    Object(IndexMap<Key, JsonNode>),
}

/// Equality: `Str` and `RawNumber` are both `JString`, and object equality
/// ignores key order.
impl PartialEq for JsonNode {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (JsonNode::Null, JsonNode::Null) => true,
            (JsonNode::Bool(a), JsonNode::Bool(b)) => a == b,
            (JsonNode::Int(a), JsonNode::Int(b)) => a == b,
            (JsonNode::Float(a), JsonNode::Float(b)) => a == b,
            (
                JsonNode::Str(a) | JsonNode::RawNumber(a),
                JsonNode::Str(b) | JsonNode::RawNumber(b),
            ) => a == b,
            (JsonNode::Array(a), JsonNode::Array(b)) => a == b,
            (JsonNode::Object(a), JsonNode::Object(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(key, value)| b.get(key.as_slice()) == Some(value))
            }
            _ => false,
        }
    }
}

impl JsonNode {
    pub fn string(value: impl AsRef<[u8]>) -> Self {
        JsonNode::Str(value.as_ref().to_vec())
    }

    pub fn int(value: i64) -> Self {
        JsonNode::Int(value)
    }

    pub fn float(value: f64) -> Self {
        JsonNode::Float(value)
    }

    pub fn boolean(value: bool) -> Self {
        JsonNode::Bool(value)
    }

    pub fn array(items: Vec<JsonNode>) -> Self {
        JsonNode::Array(items)
    }

    /// Builds an object in insertion order.
    pub fn object(entries: Vec<(&str, JsonNode)>) -> Self {
        let mut map = IndexMap::new();
        for (key, value) in entries {
            map.insert(key.as_bytes().to_vec(), value);
        }
        JsonNode::Object(map)
    }

    /// `node[key] = value` on a `JObject`: a new key appends, an existing one
    /// keeps its position (both are `IndexMap::insert`).
    pub fn set(&mut self, key: &[u8], value: JsonNode) {
        if let JsonNode::Object(fields) = self {
            fields.insert(key.to_vec(), value);
        }
    }

    /// `node.add(value)` on a `JArray`.
    pub fn push(&mut self, value: JsonNode) {
        if let JsonNode::Array(items) = self {
            items.push(value);
        }
    }

    /// `node[key]` for writing (`node[key].add(…)`, `node[key] = …`).
    pub fn get_mut(&mut self, key: &[u8]) -> Option<&mut JsonNode> {
        match self {
            JsonNode::Object(fields) => fields.get_mut(key),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsonNode::Null)
    }

    pub fn is_object(&self) -> bool {
        matches!(self, JsonNode::Object(_))
    }

    pub fn is_array(&self) -> bool {
        matches!(self, JsonNode::Array(_))
    }

    /// `getStr`: `JString` (quoted or not), else `None` (read as `""`).
    pub fn as_str(&self) -> Option<&[u8]> {
        match self {
            JsonNode::Str(value) | JsonNode::RawNumber(value) => Some(value),
            _ => None,
        }
    }

    /// `getInt`: `JInt` only, else `None` (read as `0`).
    pub fn as_int(&self) -> Option<i64> {
        match self {
            JsonNode::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// `getFloat`: `JFloat`, or a `JInt` widened, else `None` (default `0.0`).
    pub fn as_float(&self) -> Option<f64> {
        match self {
            JsonNode::Float(value) => Some(*value),
            JsonNode::Int(value) => Some(*value as f64),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&IndexMap<Key, JsonNode>> {
        match self {
            JsonNode::Object(fields) => Some(fields),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<JsonNode>> {
        match self {
            JsonNode::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonNode> {
        self.get_bytes(key.as_bytes())
    }

    pub fn get_bytes(&self, key: &[u8]) -> Option<&JsonNode> {
        match self {
            JsonNode::Object(fields) => fields.get(key),
            _ => None,
        }
    }
}
