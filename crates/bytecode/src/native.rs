use serde::{Deserialize, Serialize};

// This is a closed set of primitives, not a general-purpose FFI. Match exact
// qualified function names and keep the typed Gleam bodies for the other calls.
macro_rules! natives {
    ($($op:ident / $arity:literal => [$($module:literal : $name:literal),+ $(,)?]),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Serialize, Deserialize)]
        pub enum Native { $($op),+ }

        impl Native {
            pub fn lookup(module: &str, name: &str) -> Option<Self> {
                match (module, name) {
                    $($(($module, $name))|+ => Some(Self::$op),)+
                    _ => None,
                }
            }

            pub fn arity(self) -> usize {
                match self { $(Self::$op => $arity),+ }
            }
        }
    };
}

natives! {
    Identity / 1 => [
        "gleam/dict": "to_transient", "gleam/dict": "from_transient",
        "gleam/string": "unsafe_int_to_utf_codepoint", "gleam/string": "utf_codepoint_to_int",
        "gleam/string_tree": "from_string", "gleam/string_tree": "to_string",
    ],
    ReverseList / 1 => ["gleam/option": "reverse"],
    ReverseListAppend / 2 => ["gleam/list": "reverse_and_prepend"],
    DictNew / 0 => ["gleam/dict": "new"],
    DictSize / 1 => ["gleam/dict": "size"],
    DictHasKey / 2 => ["gleam/dict": "do_has_key"],
    DictGet / 2 => ["gleam/dict": "get"],
    DictInsert / 3 => ["gleam/dict": "do_insert", "gleam/dict": "transient_insert"],
    DictDelete / 2 => ["gleam/dict": "transient_delete"],
    DictFold / 3 => ["gleam/dict": "do_fold"],
    DictMap / 2 => ["gleam/dict": "do_map_values"],
    DictUpdate / 4 => ["gleam/dict": "transient_update_with"],
    StringLength / 1 => ["gleam/string": "length"],
    StringByteSize / 1 => [
        "gleam/string": "byte_size", "gleam/string": "code_unit_size",
        "gleam/string_tree": "byte_size",
    ],
    StringConcat / 1 => [
        "gleam/string": "concat", "gleam/string_tree": "concat", "gleam/string_tree": "from_strings",
    ],
    StringAppend / 2 => ["gleam/string_tree": "append_tree"],
    StringLowercase / 1 => ["gleam/string": "lowercase", "gleam/string_tree": "lowercase"],
    StringUppercase / 1 => ["gleam/string": "uppercase", "gleam/string_tree": "uppercase"],
    StringLess / 2 => ["gleam/string": "less_than"],
    StringGraphemeSlice / 3 => ["gleam/string": "grapheme_slice"],
    StringByteSlice / 3 => ["gleam/string": "unsafe_code_unit_slice"],
    StringCrop / 2 => ["gleam/string": "crop"],
    StringContains / 2 => ["gleam/string": "contains"],
    StringStartsWith / 2 => ["gleam/string": "starts_with"],
    StringEndsWith / 2 => ["gleam/string": "ends_with"],
    StringSplit / 3 => ["gleam/string": "erl_split", "gleam/string_tree": "erl_split"],
    StringSplitOnce / 2 => ["gleam/string": "erl_split_once"],
    StringReplace / 3 => ["gleam/string_tree": "replace"],
    StringTrim / 2 => ["gleam/string": "erl_trim"],
    StringPopGrapheme / 1 => ["gleam/string": "pop_grapheme"],
    StringToGraphemes / 1 => ["gleam/string": "to_graphemes", "gleam/string_tree": "do_to_graphemes"],
    StringFromCodepoints / 1 => ["gleam/string": "from_utf_codepoints"],
    StringRemovePrefix / 2 => ["gleam/string": "remove_prefix"],
    StringRemoveSuffix / 2 => ["gleam/string": "remove_suffix"],
    IntParse / 1 => ["gleam/int": "parse"],
    IntBaseParse / 2 => ["gleam/int": "do_base_parse"],
    IntToBase / 2 => ["gleam/int": "do_to_base_string"],
    IntToFloat / 1 => ["gleam/int": "to_float", "gleam/float": "do_to_float"],
    IntAnd / 2 => ["gleam/int": "bitwise_and"],
    IntNot / 1 => ["gleam/int": "bitwise_not"],
    IntOr / 2 => ["gleam/int": "bitwise_or"],
    IntXor / 2 => ["gleam/int": "bitwise_exclusive_or"],
    IntShiftLeft / 2 => ["gleam/int": "bitwise_shift_left"],
    IntShiftRight / 2 => ["gleam/int": "bitwise_shift_right"],
    FloatParse / 1 => ["gleam/float": "parse"],
    FloatToString / 1 => ["gleam/float": "to_string"],
    FloatCeiling / 1 => ["gleam/float": "ceiling"],
    FloatFloor / 1 => ["gleam/float": "floor"],
    FloatRound / 1 => ["gleam/float": "js_round"],
    FloatTruncate / 1 => ["gleam/float": "truncate"],
    FloatPower / 2 => ["gleam/float": "do_power"],
    FloatLog / 1 => ["gleam/float": "do_log"],
    FloatExp / 1 => ["gleam/float": "exponential"],
    FloatRandom / 0 => ["gleam/float": "random"],
    BitsFromString / 1 => ["gleam/bit_array": "from_string"],
    BitsLength / 1 => ["gleam/bit_array": "bit_size"],
    BitsByteSize / 1 => ["gleam/bit_array": "byte_size"],
    BitsSlice / 3 => ["gleam/bit_array": "slice"],
    BitsIsUtf8 / 1 => ["gleam/bit_array": "erlang_is_utf8"],
    BitsToString / 1 => ["gleam/bit_array": "unsafe_to_string"],
    BitsConcat / 1 => ["gleam/bit_array": "concat"],
    BitsToInteger / 1 => ["gleam/bit_array": "bit_array_to_int_and_size"],
    BitsEncode64 / 2 => ["gleam/bit_array": "base64_encode"],
    BitsDecode64 / 1 => ["gleam/bit_array": "decode64"],
    BitsEncode16 / 1 => ["gleam/bit_array": "base16_encode"],
    BitsDecode16 / 1 => ["gleam/bit_array": "base16_decode"],
    JsonEncode / 1 => ["glui/json": "native_encode"],
    JsonParse / 1 => ["glui/json": "native_parse"],
}
