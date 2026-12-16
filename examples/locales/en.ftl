# Settings for the review invitation preview.
heading = Language and accessibility
intro = Switch language or contrast to review the invitation layout and guest count.
language = Interface language
# Keep each language name in its own language. $tag is the host locale.
language-chinese = 简体中文
language-english = English
language-arabic = العربية
language-system = Use system ({ $tag })
contrast = High contrast
use-system-contrast = Use system contrast

# The preview announces the new guest count after each change.
preview = Invitation preview
invite-guests =
    { $count ->
        [one] { $count } guest
       *[other] { $count } guests
    }
guests = Guests
add = Add one
remove = Remove one
sample-count = Try a large number

# The placeholder doubles as the preview title until a name is entered.
review-title =
    .label = Review name
    .placeholder = Product design review
    .help = The review name appears in the invitation preview.
access-pin =
    .label = Access code
    .help = The code is not shown in the preview or exposed to screen readers. Press Enter to clear it.
