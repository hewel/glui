import lusx/style.{type Style}
import ui.{type Node}

pub fn inline(node: Node(msg), styles: List(Style)) -> Node(msg) {
  ui.Styled(node, styles)
}
