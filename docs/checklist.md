# Checks for the Kindle owner

This list grows as each part of the reader is ready. The display test is ready now. The fixture reader and live preview are also on the Kindle.

## Opening from the Kindle Library

- [ ] Open `kstack` and give it a few seconds. Does it stay open on the sign-in page or Inbox?
- [ ] If you're on the sign-in page, leave it open for 30 seconds. Can you still see and scan the QR code? Check it again after sleep and wake.
- [ ] Exit and open `kstack` again. Does the Kindle return to Home between launches?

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

## Reader test on the Kindle

Open `kstack reader test` in the Library. If it opens to a reading page, tap near the top and use the back arrow to return to the Inbox. The sample article is `Why the Lock-Keepers Left`.

- [ ] Compare the text with a book in the stock reader at the same size. Does it look too thin, too heavy, too tight, or uneven?
- [ ] Turn pages with taps and swipes in both directions. Do the tap zones work as you expect? Does the screen flash about as often as you want?
- [ ] Open a footnote or tap an image. Can you get back to the same page?
- [ ] Open `Aa` and change the size, margins, or theme. Can you keep your place as the page changes?
- [ ] Quit partway through an article and reopen the test. Does the same page return?

## Live reader and package

Open `kstack` in the Library. Use the laptop sign-in page on the Kindle if Substack does not deliver an email code. Use your own Wi-Fi. The laptop page sends the session cookie across the local network without encryption.

- [ ] Sign in and open Inbox, Saved, and History. Do they show the posts you expect?
- [ ] Open a paid post from a publication you subscribe to. Can you read past the preview?
- [ ] Download a post, turn off Wi-Fi, and reopen it. Does it keep its text, pictures, and your reading position?
- [ ] Open Comments and then a reply thread. Can you page through both?
- [ ] Use the packaged reader for one day. Note any slow page turns, visible traces, missed taps, or places where you lose your position.
