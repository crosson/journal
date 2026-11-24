/// One CBOR data item. Only the kinds the journal format allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Uint(u64),
    /// A negative number, stored as CBOR does: the value is -1 - n.
    Neg(u64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    Bool(bool),
    Null,
}

impl Value {
    /// Look up a small integer key in a map. Returns None for non-maps.
    pub fn map_get(&self, key: u64) -> Option<&Value> {
        let Value::Map(pairs) = self else {
            return None;
        };
        for (k, v) in pairs {
            if *k == Value::Uint(key) {
                return Some(v);
            }
        }
        None
    }
}
