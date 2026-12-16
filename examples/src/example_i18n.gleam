import glui/i18n

pub fn chinese() -> i18n.Translator {
  let assert Ok(locale) = i18n.parse("zh-Hans")
  let assert Ok(widgets) =
    i18n.catalog(locale, [
      #("glui-select.placeholder", i18n.Pattern("请选择")),
      #("glui-select.value", i18n.Pattern("{title}：{value}")),
      #("glui-breadcrumb.label", i18n.Pattern("面包屑导航")),
      #("glui-notification.announcement", i18n.Pattern("{title}。{message}")),
      #("glui-notification.close", i18n.Pattern("关闭通知")),
      #("glui-overlay.close", i18n.Pattern("关闭 {title}")),
      #("glui-lookup.previous", i18n.Pattern("上一组")),
      #("glui-lookup.next", i18n.Pattern("下一组")),
      #("glui-data.empty", i18n.Pattern("没有记录")),
      #("glui-data.rows", i18n.Pattern("数据行")),
      #("glui-data.select", i18n.Pattern("选择")),
      #("glui-data.sort", i18n.Pattern("{title}，切换排序")),
      #("glui-data.sort-ascending", i18n.Pattern("{title}，升序，切换排序")),
      #("glui-data.sort-descending", i18n.Pattern("{title}，降序，切换排序")),
      #("glui-data.resize-column", i18n.Pattern("调整{title}列宽；使用左右方向键")),
      #("glui-pagination.label", i18n.Pattern("分页")),
      #("glui-pagination.first", i18n.Pattern("首页")),
      #("glui-pagination.previous", i18n.Pattern("上一页")),
      #("glui-pagination.next", i18n.Pattern("下一页")),
      #("glui-pagination.last", i18n.Pattern("末页")),
      #("glui-tree.empty", i18n.Pattern("没有目录")),
      #("glui-menu.bar", i18n.Pattern("菜单栏")),
      #("glui-markdown.image", i18n.Pattern("[图片：{title}]")),
      #("glui-markdown.quote", i18n.Pattern("引用")),
      #("glui-markdown.code", i18n.Pattern("代码或纯文本")),
      #("glui-markdown.table", i18n.Pattern("表格")),
      #("glui-resize.value", i18n.Pattern("{title}：{value}")),
    ])
  i18n.with_overlay(i18n.for_locale(locale), widgets)
}
