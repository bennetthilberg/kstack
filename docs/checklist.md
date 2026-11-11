# Checks for the Kindle owner

This list grows as each part of the reader is ready. The display test is ready now. The rest of the checks will use the reader itself.

## Display test

Open `kstack display test` in the Kindle Library. Tap `Try A` to open software dark. Tap `Try B` to open driver dark.

- [ ] Count the gray steps on the test card. Can you see all 16?
- [ ] Turn ten pages in each mode. Which leaves fewer traces of the previous page? Which feels faster?
- [ ] Tap the buttons in each mode. Does each button show the press immediately?
- [ ] Put the Kindle to sleep and wake it. Does the test return to the same page? Is the page clean?
- [ ] Tap `Exit`. Do you see the Kindle home screen and status bar?

## Library

Run `cargo run -p sim --bin kstack-sim` on the Mac if you want to try the library screens before the Kindle build. Press T to switch themes. Use the mouse as a finger.

- [ ] Open Inbox, Saved, and History. Are the row titles, progress bars, and dates easy to read?
- [ ] Swipe in the Inbox to turn a page. Does each page show whole rows?
- [ ] Long-press an Inbox row. Is the menu easy to read without hiding more of the list than needed?
