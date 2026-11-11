# Build decisions

## Display size

The mockups use a 1264 × 1680 canvas. On firmware 5.20.2, both the framebuffer and the stock X11 desktop report 1272 × 1696. The touchscreen reports the same range. The display test uses the measured size. Keep the original mockups as the reference for the reader layout.

## Display launcher

The launcher waits for the Library runner to return to Home. kstack puts an empty X11 window above Home so stock draws stay behind the reader. It still writes its own pixels straight to the framebuffer. The window goes away during sleep or when kstack exits, so the stock window manager can keep running. The older launcher opened a webview in between; leaving that step out saves a startup delay and avoids the webview's late repaint.

The reader now uses the Kindle driver's dark mode by default. Dark page turns use GLKW16 and skip the periodic cleaning refresh. The display test still lets you compare both dark modes.

The upper-right corner and the reader's three-dot menu open Kindle Quick Settings. kstack gives the display and touchscreen back to the Kindle. Once the panel opens, kstack puts a copy of the reading page beneath it in a window that lets touches pass through.

## Recommendations

For You keeps the article order from Substack's signed-in feed. It skips Notes, videos, and podcasts. It asks for more recommendations one feed page at a time because some pages contain few articles.

## Sign-in

The Kindle reached Substack and Substack accepted the email request. No code or link appeared during the test. Use the laptop handoff first. Keep the email route available for a later test.

## Reader samples

The local fixtures contain 39 posts from 14 publications and comment threads with 7 and 597 comments. They cover code, math, pull quotes, paid previews, and posts over 10,000 words. Every sampled post has a cover image in the API response. The reader still needs a test case with no cover image.

## Library mockups

The Inbox and the row menu omit the controls reserved for the stretch features. The three-dot menu moves next to the new-post count. The row menu has four actions, so it is 60 logical pixels shorter than the mockup. The display test still uses the measured Kindle framebuffer size.
