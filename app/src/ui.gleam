import lusx/style.{type Style}

pub type Node(msg) {
  Column(List(Node(msg)))
  Row(List(Node(msg)))
  Text(String)
  Button(String)
  OnClick(Node(msg), msg)
  Styled(Node(msg), List(Style))
}

pub fn column(children: List(Node(msg))) -> Node(msg) {
  Column(children)
}

pub fn row(children: List(Node(msg))) -> Node(msg) {
  Row(children)
}

pub fn text(value: String) -> Node(msg) {
  Text(value)
}

pub fn button(label: String) -> Node(msg) {
  Button(label)
}

pub fn on_click(node: Node(msg), message: msg) -> Node(msg) {
  OnClick(node, message)
}
