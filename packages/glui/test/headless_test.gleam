import headless/boolean_controls_test
import headless/combobox_test
import headless/foundations_test
import headless/groups_test
import headless/menu_test
import headless/select_test
import headless/surfaces_test
import headless/ui_test

pub fn run() {
  foundations_test.run()
  boolean_controls_test.run()
  groups_test.run()
  select_test.run()
  combobox_test.run()
  menu_test.run()
  surfaces_test.run()
  ui_test.run()
}
