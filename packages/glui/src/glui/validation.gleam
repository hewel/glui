import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string

/// A validation rule names the control to focus when its check fails.
pub type Rule(model) {
  Rule(field: String, check: fn(model) -> Option(String))
}

/// A single field issue. The field is the rendered control's ID.
pub type Issue {
  Issue(field: String, message: String)
}

/// Evaluate all rules in order. A rule can skip fields not currently applicable.
pub fn validate(model: model, rules: List(Rule(model))) -> List(Issue) {
  list.filter_map(rules, fn(rule) {
    case rule.check(model) {
      Some(message) -> Ok(Issue(rule.field, message))
      None -> Error(Nil)
    }
  })
}

/// Return the first message attached to a control, if any.
pub fn error_for(issues: List(Issue), id: String) -> Option(String) {
  case list.find(issues, fn(issue) { issue.field == id }) {
    Ok(issue) -> Some(issue.message)
    Error(_) -> None
  }
}

/// Require non-whitespace text and return the supplied message on failure.
pub fn required(value: String, message: String) -> Option(String) {
  case string.trim(value) {
    "" -> Some(message)
    _ -> None
  }
}
