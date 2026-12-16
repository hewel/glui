# Settings for the review invitation preview.
heading = اللغة وإمكانية الوصول
intro = بدّل اللغة أو التباين لمراجعة تخطيط الدعوة وعدد المشاركين.
language = لغة الواجهة
# Keep each language name in its own language. $tag is the host locale.
language-chinese = 简体中文
language-english = English
language-arabic = العربية
language-system = لغة النظام ({ $tag })
contrast = تباين عالٍ
use-system-contrast = تباين النظام

# The preview announces the new guest count after each change.
preview = معاينة الدعوة
invite-guests =
    { $count ->
        [0] لا يوجد مشاركون
        [one] مشارك واحد
        [two] مشاركان
        [few] { $count } مشاركين
        [many] { $count } مشاركًا
       *[other] { $count } مشارك
    }
guests = عدد المشاركين
add = إضافة مشارك
remove = إزالة مشارك
sample-count = مثال لعدد كبير

# The placeholder doubles as the preview title until a name is entered.
review-title =
    .label = اسم المراجعة
    .placeholder = مراجعة تصميم المنتج
    .help = يظهر اسم المراجعة في معاينة الدعوة.
access-pin =
    .label = رمز الدخول
    .help = لا يظهر الرمز في المعاينة ولا يُعرض لقارئ الشاشة. اضغط Enter لمسحه.
