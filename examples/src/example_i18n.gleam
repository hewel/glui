import example_messages
import glui/i18n

pub fn chinese() -> i18n.Translator {
  let assert Ok(locale) = i18n.parse("zh-Hans")
  example_messages.translator([locale])
}
