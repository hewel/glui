%% Use OTP's JSON decoder for SDK tests; the native VM supplies glui/json in apps.
-module(glui_json).
-export([parse/1]).

parse(Source) ->
    try {ok, value(json:decode(Source))}
    catch error:Reason -> {error, iolist_to_binary(io_lib:format("~p", [Reason]))}
    end.

value(V) when is_list(V) -> {array, lists:map(fun value/1, V)};
value(V) when is_binary(V) -> {string, V};
value(V) when is_integer(V) -> {int, V};
value(V) when is_float(V) -> {float, V};
value(V) when is_map(V) -> {object, [{K, value(X)} || {K, X} <- lists:sort(maps:to_list(V))]};
value(null) -> null;
value(V) when is_boolean(V) -> {bool, V}.
