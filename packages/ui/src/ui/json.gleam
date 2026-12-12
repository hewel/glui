//// A typed JSON codec for the native UI runtime.

import gleam/list

pub type Value {
  Null
  Bool(Bool)
  Int(Int)
  Float(Float)
  String(String)
  Array(List(Value))
  Object(List(#(String, Value)))
}

/// Parses one complete JSON value. Duplicate object fields use the last value,
/// and decoded fields are sorted by key. Integral literals must fit a signed
/// 64-bit integer; decimal and exponent literals must fit a finite float.
pub fn parse(source: String) -> Result(Value, String) {
  native_parse(source)
}

/// Encodes compact JSON with object fields sorted by key. If an object was
/// assembled with duplicate keys, the last value is encoded.
pub fn encode(value: Value) -> String {
  native_encode(value)
}

/// Gets the last field with this key; wrong value types and missing keys return
/// `Error(Nil)`.
pub fn get(value: Value, key: String) -> Result(Value, Nil) {
  case value {
    Object(fields) ->
      list.fold(fields, Error(Nil), fn(found, field) {
        case field.0 == key {
          True -> Ok(field.1)
          False -> found
        }
      })
    _ -> Error(Nil)
  }
}

pub fn as_string(value: Value) -> Result(String, Nil) {
  case value {
    String(string) -> Ok(string)
    _ -> Error(Nil)
  }
}

pub fn as_int(value: Value) -> Result(Int, Nil) {
  case value {
    Int(int) -> Ok(int)
    _ -> Error(Nil)
  }
}

pub fn as_float(value: Value) -> Result(Float, Nil) {
  case value {
    Float(float) -> Ok(float)
    _ -> Error(Nil)
  }
}

pub fn as_bool(value: Value) -> Result(Bool, Nil) {
  case value {
    Bool(bool) -> Ok(bool)
    _ -> Error(Nil)
  }
}

pub fn as_array(value: Value) -> Result(List(Value), Nil) {
  case value {
    Array(array) -> Ok(array)
    _ -> Error(Nil)
  }
}

pub fn as_object(value: Value) -> Result(List(#(String, Value)), Nil) {
  case value {
    Object(object) -> Ok(object)
    _ -> Error(Nil)
  }
}

@external(erlang, "native_ui_json", "parse")
@external(javascript, "native_ui_json", "parse")
fn native_parse(source: String) -> Result(Value, String)

@external(erlang, "native_ui_json", "encode")
@external(javascript, "native_ui_json", "encode")
fn native_encode(value: Value) -> String
