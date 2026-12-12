// The framework docs group compound parts under one entry (e.g. Checkbox
// Group), but give Textarea and Preferences their own pages.
function entry(name: string, summary: string) {
  return { slug: name.toLowerCase().replaceAll(" ", "-"), name, summary }
}

export const catalog = [
  entry("Accordion", "手风琴，逐项展开或收起多段内容"),
  entry("Alert Dialog", "确认对话框，在继续前确认重要操作"),
  entry("Autocomplete", "自动补全，输入时提供文字建议"),
  entry("Avatar", "头像，设置成员名称和替代内容"),
  entry("Button", "按钮，执行操作并处理禁用状态"),
  entry("Calendar", "日历，按月选择日期或区间"),
  entry("Carousel", "轮播，翻阅一组幻灯片"),
  entry("Checkbox", "复选框，独立切换选项"),
  entry("Collapsible", "折叠面板，展开或收起更多选项"),
  entry("Color Picker", "取色器，通过色板、滑块或色值选色"),
  entry("Combobox", "组合框，搜索并选择一项或多项"),
  entry("Command", "命令面板，搜索和执行操作"),
  entry("Date Input", "日期输入框，分段填写年月日"),
  entry("Date Picker", "日期选择器，输入日期或从日历中选取"),
  entry("Dialog", "对话框，在当前页面上处理独立任务"),
  entry("Drawer", "抽屉，从窗口边缘拉出面板"),
  entry("Field", "表单字段，关联标签、说明和校验信息"),
  entry("File Input", "文件输入框，选择并预览内置文件"),
  entry("Hover Card", "悬浮卡片，预览链接指向的内容"),
  entry("Image Cropper", "图片裁剪，调整取景区域和缩放比例"),
  entry("Input", "文本输入框，编辑单行文字"),
  entry("Label", "标签，为输入控件提供名称"),
  entry("Listbox", "列表框，在可见的列表中选择项目"),
  entry("Menu", "菜单，列出当前可用的操作"),
  entry("Menubar", "菜单栏，在多个应用菜单间移动"),
  entry("Meter", "量表，显示已知范围内的测量值"),
  entry("Navigation Menu", "导航菜单，按组浏览页面链接"),
  entry("Number Input", "数字输入框，输入数值或按步长调整"),
  entry("OTP Input", "一次性验证码输入框，支持分格填写"),
  entry("Pagination", "分页，按页码切换内容"),
  entry("Password Input", "密码输入框，显示或隐藏输入内容"),
  entry("Popover", "弹出面板，在触发按钮旁显示内容"),
  entry("Preferences", "偏好设置，根据用户选择切换页面属性"),
  entry("Progress", "进度条，显示任务完成比例"),
  entry("Radio", "单选框，从一组选项中选定一项"),
  entry("Rating", "评分，按星级选择分数"),
  entry("Resizable", "可调面板，拖动分隔线调整布局"),
  entry("Scroll Area", "滚动区域，显示滚动条和边缘提示"),
  entry("Segmented Control", "分段选择器，切换文字排版的对齐方式"),
  entry("Select", "下拉选择器，从弹出列表中选择项目"),
  entry("Separator", "分隔线，区分相邻的内容组"),
  entry("Slider", "滑块，拖动调节数值或区间"),
  entry("Switch", "开关，启用或停用设置"),
  entry("Tabs", "选项卡，在关联的内容面板之间切换"),
  entry("Textarea", "多行文本框，编辑较长的文字"),
  entry("Time Input", "时间输入框，分段填写时分秒"),
  entry("Timeline", "时间线，按时间顺序浏览事件"),
  entry("Toast", "短时通知，显示操作结果或撤销入口"),
  entry("Toggle", "切换按钮，保留按下或松开状态"),
  entry("Token Input", "标记输入框，在文本中嵌入标签或引用"),
  entry("Toolbar", "工具栏，用方向键在一组控件中移动"),
  entry("Tooltip", "工具提示，悬停或聚焦时显示简短说明"),
  entry("Tree", "树形视图，展开和浏览层级内容"),
  entry("Trigger Menu", "触发菜单，输入特定字符后显示建议"),
  entry("Waterfall", "瀑布图，在同一时间轴上比较耗时"),
]

export function matchingComponents(query: string) {
  const term = query.trim().toLowerCase()
  return term ? catalog.filter(({ slug, name, summary }) =>
    slug.includes(term) || name.toLowerCase().includes(term) || summary.toLowerCase().includes(term)) : catalog
}
