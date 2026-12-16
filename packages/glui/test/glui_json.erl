%% Use OTP's JSON codec for SDK tests; the native VM supplies glui/json in apps.
-module(glui_json).
-export([parse/1, encode/1]).

parse(Source) ->
    try {ok, value(json:decode(Source))}
    catch error:Reason -> {error, iolist_to_binary(io_lib:format("~p", [Reason]))}
    end.

encode(Value) ->
    iolist_to_binary(json:encode(Value, fun encode_value/2)).

encode_value(null, _Encoder) -> <<"null">>;
encode_value({bool, V}, Encoder) -> Encoder(V, Encoder);
encode_value({int, V}, Encoder) -> Encoder(V, Encoder);
encode_value({float, V}, Encoder) -> Encoder(V, Encoder);
encode_value({string, V}, Encoder) -> Encoder(V, Encoder);
encode_value({array, Items}, Encoder) -> json:encode_list(Items, Encoder);
encode_value({object, Fields}, Encoder) ->
    Sorted = lists:sort(maps:to_list(maps:from_list(Fields))),
    json:encode_key_value_list(Sorted, Encoder);
encode_value(Other, Encoder) ->
    json:encode_value(Other, Encoder).

value(V) when is_list(V) -> {array, lists:map(fun value/1, V)};
value(V) when is_binary(V) -> {string, V};
value(V) when is_integer(V) -> {int, V};
value(V) when is_float(V) -> {float, V};
value(V) when is_map(V) -> {object, [{K, value(X)} || {K, X} <- lists:sort(maps:to_list(V))]};
value(null) -> null;
value(V) when is_boolean(V) -> {bool, V}.
