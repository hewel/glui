# Settings for the review invitation preview.
heading = 语言与可访问性
intro = 切换语言或对比度，查看评审邀请的排版与人数。
language = 界面语言
# Keep each language name in its own language. $tag is the host locale.
language-chinese = 简体中文
language-english = English
language-arabic = العربية
language-system = 跟随系统 ({ $tag })
contrast = 高对比度
use-system-contrast = 使用系统对比度

# The preview announces the new guest count after each change.
preview = 邀请预览
invite-guests = { $count } 位参与者
guests = 参与人数
add = 增加一人
remove = 减少一人
sample-count = 大数字示例

# The placeholder doubles as the preview title until a name is entered.
review-title =
    .label = 评审名称
    .placeholder = 产品设计评审
    .help = 评审名称会显示在邀请预览中。
access-pin =
    .label = 访问口令
    .help = 口令不会显示在预览中或向屏幕阅读器公开。按 Enter 清除。

# Shared widget labels and screen reader announcements across the examples.
glui-select =
    .placeholder = 请选择
    .value = { $title }：{ $value }
glui-breadcrumb =
    .label = 面包屑导航
glui-notification =
    .announcement = { $title }。{ $message }
    .close = 关闭通知
glui-overlay =
    .close = 关闭 { $title }
glui-lookup =
    .previous = 上一组
    .next = 下一组

# In the data grid, $title is the column heading.
glui-data =
    .empty = 没有记录
    .rows = 数据行
    .select = 选择
    .sort = { $title }，切换排序
    .sort-ascending = { $title }，升序，切换排序
    .sort-descending = { $title }，降序，切换排序
    .resize-column = 调整{ $title }列宽；使用左右方向键
glui-pagination =
    .label = 分页
    .first = 首页
    .previous = 上一页
    .next = 下一页
    .last = 末页

glui-tree =
    .empty = 没有目录
glui-menu =
    .bar = 菜单栏
glui-markdown =
    .image = [图片：{ $title }]
    .quote = 引用
    .code = 代码或纯文本
    .table = 表格
glui-resize =
    .value = { $title }：{ $value }
