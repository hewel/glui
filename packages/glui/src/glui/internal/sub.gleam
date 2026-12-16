// Constructor order and arity are the native host ABI. Keep the SSE types
// parametric here so locale subscriptions need not depend on effect errors.
pub type Subscription(msg, source, event, host_event) {
  None
  Batch(List(Subscription(msg, source, event, host_event)))
  Every(Int, fn(Int) -> msg)
  File(String, fn(String) -> msg)
  Resize(fn(Int, Int) -> msg)
  Focus(fn(Bool) -> msg)
  Key(String, msg)
  Keys(fn(String) -> msg)
  Background(fn(Bool) -> msg)
  Open(msg)
  Close(msg)
  Theme(fn(String) -> msg)
  Platform(String, fn(String) -> msg)
  Frame(fn(Int) -> msg)
  Scope(String, Subscription(msg, source, event, host_event))
  WindowMessage(String, fn(String, String) -> msg)
  Sse(String, source, fn(event) -> msg)
  Host(String, String, BitArray, fn(host_event) -> msg)
}
