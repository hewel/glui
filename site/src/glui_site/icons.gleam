// UI line icons sourced from Kubai Icons (icons-line, 24x24 optical stroke 1.5).
// Copyright (c) 2026 Kubai087. Licensed under the Kubai Icons License.
import lustre/attribute.{attribute, class}
import lustre/element.{type Element}
import lustre/element/svg

/// Official Glui S01 (`s01-optical`) Fluent squircle-stack logo in Editorial Rose-Wine
/// (distinctive single brand hue: 0.30 rear squircle + 1.0 foreground bezel + 1.0 active core).
/// Pass a unique `uid` per instance on the same page so SVG defs/clipPath IDs never collide.
pub fn glui_logo(uid: String, classes: String) -> Element(msg) {
  let clip_id = "glui-s01-reveal-" <> uid
  let ink_grad = "glui-s01-ink-" <> uid
  let reveal_d =
    "M0.5 0.5H39.5V39.5H0.5ZM22 8.4C15.948 8.4 12.752 8.4 10.576 10.576S8.4 15.948 8.4 22S8.4 31.248 10.576 33.424S15.948 35.6 22 35.6S31.248 35.6 33.424 33.424S35.6 28.052 35.6 22S35.6 12.752 33.424 10.576S28.052 8.4 22 8.4Z"
  let rear_d =
    "M16.8 3.2C10.748 3.2 7.552 3.2 5.376 5.376S3.2 10.748 3.2 16.8S3.2 26.048 5.376 28.224S10.748 30.4 16.8 30.4S26.048 30.4 28.224 28.224S30.4 22.852 30.4 16.8S30.4 7.552 28.224 5.376S22.852 3.2 16.8 3.2Z"
  let frame_d =
    "M22 8.4C15.948 8.4 12.752 8.4 10.576 10.576S8.4 15.948 8.4 22S8.4 31.248 10.576 33.424S15.948 35.6 22 35.6S31.248 35.6 33.424 33.424S35.6 28.052 35.6 22S35.6 12.752 33.424 10.576S28.052 8.4 22 8.4ZM22 12.6C17.817 12.6 15.345 12.6 13.972 13.972S12.6 17.817 12.6 22S12.6 28.655 13.972 30.028S17.817 31.4 22 31.4S28.655 31.4 30.028 30.028S31.4 26.183 31.4 22S31.4 15.345 30.028 13.972S26.183 12.6 22 12.6Z"
  let core_d =
    "M21.3 17.2C19.476 17.2 18.594 17.2 17.897 17.897S17.2 19.476 17.2 21.3S17.2 24.006 17.897 24.703S19.476 25.4 21.3 25.4S24.006 25.4 24.703 24.703S25.4 23.124 25.4 21.3S25.4 18.594 24.703 17.897S23.124 17.2 21.3 17.2Z"

  svg.svg(
    [
      attribute("viewBox", "0 0 40 40"),
      attribute("fill", "none"),
      attribute("aria-hidden", "true"),
      class("glui-logo-svg " <> classes),
    ],
    [
      svg.defs([], [
        svg.clip_path([attribute("id", clip_id)], [
          svg.path([
            attribute("fill", "#000"),
            attribute("clip-rule", "evenodd"),
            attribute("d", reveal_d),
          ]),
        ]),
        svg.linear_gradient(
          [
            attribute("id", ink_grad),
            attribute("gradientUnits", "userSpaceOnUse"),
            attribute("x1", "6"),
            attribute("y1", "6"),
            attribute("x2", "35"),
            attribute("y2", "35"),
          ],
          [
            svg.stop([attribute("offset", "0%"), attribute("stop-color", "#B4435D")]),
            svg.stop([attribute("offset", "100%"), attribute("stop-color", "#8E2C43")]),
          ],
        ),
      ]),
      // Translucent rear squircle window (watertight clipped around foreground frame)
      svg.g([attribute("clip-path", "url(#" <> clip_id <> ")")], [
        svg.path([
          class("glui-logo-rear"),
          attribute("fill", "url(#" <> ink_grad <> ")"),
          attribute("fill-opacity", "0.3"),
          attribute("d", rear_d),
        ]),
      ]),
      // Foreground 4.2u continuous squircle bezel
      svg.path([
        attribute("fill", "url(#" <> ink_grad <> ")"),
        attribute("fill-rule", "evenodd"),
        attribute("d", frame_d),
      ]),
      // Centered active viewport core
      svg.path([
        class("glui-logo-core"),
        attribute("fill", "url(#" <> ink_grad <> ")"),
        attribute("d", core_d),
      ]),
    ],
  )
}

pub fn glui_mark(classes: String) -> Element(msg) {
  glui_logo("nav", classes)
}

pub fn github(classes: String) -> Element(msg) {
  svg.svg(
    [
      attribute("viewBox", "0 0 24 24"),
      attribute("fill", "currentColor"),
      attribute("aria-hidden", "true"),
      class(classes),
    ],
    [
      svg.path([
        attribute(
          "d",
          "M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0-.237-.008-.868-.013-1.703-2.782.605-3.369-1.343-3.369-1.343-.454-1.158-1.11-1.466-1.11-1.466-.908-.62.069-.608.069-.608 1.003.07 1.53 1.032 1.53 1.032.892 1.53 2.341 1.088 2.91.832.092-.647.35-1.088.636-1.338-2.22-.253-4.555-1.113-4.555-4.951 0-1.093.39-1.988 1.029-2.688-.103-.253-.446-1.272.098-2.65 0 0 .84-.27 2.75 1.026A9.564 9.564 0 0 1 12 6.844a9.59 9.59 0 0 1 2.504.337c1.909-1.296 2.747-1.027 2.747-1.027.546 1.379.202 2.398.1 2.651.64.7 1.028 1.595 1.028 2.688 0 3.848-2.339 4.695-4.566 4.943.359.309.678.92.678 1.855 0 1.338-.012 2.419-.012 2.747 0 .268.18.58.688.482A10.02 10.02 0 0 0 22 12.017C22 6.484 17.522 2 12 2Z",
        ),
      ]),
    ],
  )
}

fn kubai_line(classes: String, paths: List(String)) -> Element(msg) {
  svg.svg(
    [
      attribute("viewBox", "0 0 24 24"),
      attribute("fill", "none"),
      attribute("stroke", "currentColor"),
      attribute("stroke-width", "1.65"),
      attribute("stroke-linecap", "round"),
      attribute("stroke-linejoin", "round"),
      attribute("aria-hidden", "true"),
      class(classes),
    ],
    list_map(paths, fn(d) { svg.path([attribute("d", d)]) }),
  )
}

fn list_map(items: List(a), f: fn(a) -> b) -> List(b) {
  case items {
    [] -> []
    [head, ..tail] -> [f(head), ..list_map(tail, f)]
  }
}

pub fn arrow_right(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M3.05 12L19.55 12M14.55 7L19.55 12L14.55 17",
  ])
}

pub fn arrow_left(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M20.95 12L4.45 12M9.45 17L4.45 12L9.45 7",
  ])
}

pub fn chevron_right(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M9.5 18L15.5 12L9.5 6",
  ])
}

pub fn chevron_left(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M14.5 6L8.5 12L14.5 18",
  ])
}

pub fn copy(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M3.75 8.25C3.75 6.393 3.75 5.214 4.482 4.482C5.214 3.75 6.393 3.75 8.25 3.75L10.75 3.75C12.607 3.75 13.786 3.75 14.518 4.482C15.25 5.214 15.25 6.393 15.25 8.25L15.25 10.75C15.25 12.607 15.25 13.786 14.518 14.518C13.786 15.25 12.607 15.25 10.75 15.25L8.25 15.25C6.393 15.25 5.214 15.25 4.482 14.518C3.75 13.786 3.75 12.607 3.75 10.75Z",
    "M8.75 13.25C8.75 11.393 8.75 10.214 9.482 9.482C10.214 8.75 11.393 8.75 13.25 8.75L15.75 8.75C17.607 8.75 18.786 8.75 19.518 9.482C20.25 10.214 20.25 11.393 20.25 13.25L20.25 15.75C20.25 17.607 20.25 18.786 19.518 19.518C18.786 20.25 17.607 20.25 15.75 20.25L13.25 20.25C11.393 20.25 10.214 20.25 9.482 19.518C8.75 18.786 8.75 17.607 8.75 15.75Z",
  ])
}

pub fn check(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M3.75 11.788L9.543 17.58L20.25 5.82",
  ])
}

pub fn terminal(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M2.75 10.6C2.75 8.185 2.75 6.654 3.702 5.702C4.654 4.75 6.185 4.75 8.6 4.75L15.4 4.75C17.815 4.75 19.346 4.75 20.298 5.702C21.25 6.654 21.25 8.185 21.25 10.6L21.25 13.4C21.25 15.815 21.25 17.346 20.298 18.298C19.346 19.25 17.815 19.25 15.4 19.25L8.6 19.25C6.185 19.25 4.654 19.25 3.702 18.298C2.75 17.346 2.75 15.815 2.75 13.4Z",
    "M7 9L10 12L7 15",
    "M12.5 15L16.5 15",
  ])
}

pub fn book_open(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M12 8.75A3 3 0 0 1 15 5.75H19.5A1.75 1.75 0 0 1 21.25 7.5V15.5A1.75 1.75 0 0 1 19.5 17.25H15A3 3 0 0 0 12 20.25A3 3 0 0 0 9 17.25H4.5A1.75 1.75 0 0 1 2.75 15.5V7.5A1.75 1.75 0 0 1 4.5 5.75H9A3 3 0 0 1 12 8.75Z",
    "M12 8.75L12 20.25",
    "M12 8.75A3 3 0 0 1 15 5.75H19.5A1.75 1.75 0 0 1 21.25 7.5V15.5A1.75 1.75 0 0 1 19.5 17.25H15A3 3 0 0 0 12 20.25Z",
  ])
}

pub fn code(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M7.5 7L3 12L7.5 17",
    "M13 4L11 20",
    "M16.5 7L21 12L16.5 17",
  ])
}

pub fn external_link(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M10 6.75H6.5A2.75 2.75 0 0 0 3.75 9.5V17.5A2.75 2.75 0 0 0 6.5 20.25H14.5A2.75 2.75 0 0 0 17.25 17.5V14",
    "M11 13L20.25 3.75M14.593 3.75L20.25 3.75L20.25 9.407",
  ])
}

pub fn file_text(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M4.75 8.6C4.75 6.185 4.75 4.654 5.702 3.702C6.654 2.75 8.185 2.75 10.6 2.75L13.4 2.75C15.815 2.75 17.346 2.75 18.298 3.702C19.25 4.654 19.25 6.185 19.25 8.6L19.25 15.4C19.25 17.815 19.25 19.346 18.298 20.298C17.346 21.25 15.815 21.25 13.4 21.25L10.6 21.25C8.185 21.25 6.654 21.25 5.702 20.298C4.75 19.346 4.75 17.815 4.75 15.4Z",
    "M8.25 8L15.75 8",
    "M8.25 12L15.75 12",
    "M8.25 16L12.375 16",
  ])
}

pub fn menu(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M3.75 5L20.25 5",
    "M3.75 12L20.25 12",
    "M3.75 19L20.25 19",
  ])
}

pub fn close(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M5.75 5.75L18.25 18.25M18.25 5.75L5.75 18.25",
  ])
}

pub fn shield(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M4.75 6A3.25 3.25 0 0 1 8 2.75H16A3.25 3.25 0 0 1 19.25 6V11.5A10.181 10.181 0 0 1 12 21.25A10.181 10.181 0 0 1 4.75 11.5Z",
  ])
}

pub fn zap(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M13.25 6.905C13.452 4.405 13.528 3.469 12.832 3.2C12.135 2.931 11.562 3.675 10.031 5.66L5.836 11.101C4.913 12.298 4.462 12.882 4.736 13.441C5.011 14 5.75 14 7.261 14L11 14L10.75 17.095C10.548 19.595 10.472 20.531 11.168 20.8C11.865 21.069 12.438 20.325 13.969 18.34L18.164 12.899C19.087 11.702 19.538 11.118 19.264 10.559C18.989 10 18.25 10 16.739 10L13 10Z",
  ])
}

pub fn layers(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M4 16.66L12 20.02L20 16.66",
    "M4 12.56L12 15.92L20 12.56",
    "M7.218 9.811C5.261 8.989 4.375 8.618 4.375 7.82C4.375 7.022 5.261 6.651 7.218 5.829L10.954 4.259C11.386 4.078 11.698 3.947 12 3.947C12.302 3.947 12.614 4.078 13.046 4.259L16.782 5.829C18.739 6.651 19.625 7.022 19.625 7.82C19.625 8.618 18.739 8.989 16.782 9.811L13.046 11.381C12.614 11.562 12.302 11.693 12 11.693C11.698 11.693 11.386 11.562 10.954 11.381Z",
  ])
}

pub fn globe(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M2.75 12A9.25 9.25 0 1 1 21.25 12A9.25 9.25 0 1 1 2.75 12Z",
    "M12 2.75A4.6 9.25 0 0 0 12 21.25",
    "M12 2.75A4.6 9.25 0 0 1 12 21.25",
    "M2.75 12L21.25 12",
    "M12 2.75A8.993 9.25 0 0 0 12 21.25",
  ])
}

pub fn package_box(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M10.868 4.27C11.335 4.035 11.668 3.867 12 3.867C12.332 3.867 12.665 4.035 13.132 4.27L19.061 7.252C19.552 7.499 19.893 7.67 20.072 7.96C20.25 8.25 20.25 8.632 20.25 9.181L20.25 14.819C20.25 15.368 20.25 15.75 20.072 16.04C19.893 16.33 19.552 16.501 19.061 16.748L13.132 19.73C12.665 19.965 12.332 20.133 12 20.133C11.668 20.133 11.335 19.965 10.868 19.73L4.939 16.748C4.448 16.501 4.107 16.33 3.928 16.04C3.75 15.75 3.75 15.368 3.75 14.819L3.75 9.181C3.75 8.632 3.75 8.25 3.928 7.96C4.107 7.67 4.448 7.499 4.939 7.252Z",
    "M3.938 7.945L12 12L20.062 7.945M12 12L12 20.133",
  ])
}

pub fn cpu(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M9 3.75L9 5.75M9 20.25L9 18.25M3.75 9L5.75 9M20.25 9L18.25 9M15 3.75L15 5.75M15 20.25L15 18.25M3.75 15L5.75 15M20.25 15L18.25 15",
    "M5.75 10.7C5.75 8.657 5.75 7.361 6.555 6.555C7.361 5.75 8.657 5.75 10.7 5.75L13.3 5.75C15.343 5.75 16.639 5.75 17.445 6.555C18.25 7.361 18.25 8.657 18.25 10.7L18.25 13.3C18.25 15.343 18.25 16.639 17.445 17.445C16.639 18.25 15.343 18.25 13.3 18.25L10.7 18.25C8.657 18.25 7.361 18.25 6.555 17.445C5.75 16.639 5.75 15.343 5.75 13.3Z",
    "M9.75 11.1C9.75 10.543 9.75 10.189 9.97 9.97C10.189 9.75 10.543 9.75 11.1 9.75L12.9 9.75C13.457 9.75 13.811 9.75 14.03 9.97C14.25 10.189 14.25 10.543 14.25 11.1L14.25 12.9C14.25 13.457 14.25 13.811 14.03 14.03C13.811 14.25 13.457 14.25 12.9 14.25L11.1 14.25C10.543 14.25 10.189 14.25 9.97 14.03C9.75 13.811 9.75 13.457 9.75 12.9Z",
  ])
}

pub fn app_window(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M2.75 10.6C2.75 8.185 2.75 6.654 3.702 5.702C4.654 4.75 6.185 4.75 8.6 4.75L15.4 4.75C17.815 4.75 19.346 4.75 20.298 5.702C21.25 6.654 21.25 8.185 21.25 10.6L21.25 13.4C21.25 15.815 21.25 17.346 20.298 18.298C19.346 19.25 17.815 19.25 15.4 19.25L8.6 19.25C6.185 19.25 4.654 19.25 3.702 18.298C2.75 17.346 2.75 15.815 2.75 13.4Z",
    "M3.5 9L20.5 9",
  ])
}

pub fn search(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M3.75 10A6.25 6.25 0 1 1 16.25 10A6.25 6.25 0 1 1 3.75 10Z",
    "M14.419 14.419L20.25 20.25",
  ])
}

pub fn hash_mark(classes: String) -> Element(msg) {
  kubai_line(classes, [
    "M4.5 9.25L19.5 9.25",
    "M4.5 14.75L19.5 14.75",
    "M10 3.75L8 20.25",
    "M16 3.75L14 20.25",
  ])
}
