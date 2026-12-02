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
- [x] Checked that a dark-mode row press uses one shade of gray and clears as the finger starts moving.
- [ ] Long-press an Inbox row. Is the menu easy to read without hiding more of the list than needed?

## Search

- [x] Searched for posts on the signed-in Kindle. The arrow and swipe turned pages, and page five loaded from a second batch. Back from a post returned to the same query and page.
- [x] Found Construction Physics under Publications, paged through its archive, and opened a post from a later page.
- [x] Checked the keyboard, recent searches, and the prompt to edit an unmatched query.
- [x] Typed and turned a results page in driver dark mode on the Kindle. The keyboard pixels stayed the same while typing, and the driver did not receive a full-screen update.
- [x] Found and opened a cached post through Library search with Wi-Fi off.
- [ ] Look up something you saved a while ago and a publication you follow. See how the keyboard and page controls feel in normal use.

## Reader test on the Kindle

Open `kstack reader test` in the Library. If it opens to a reading page, tap near the top and use the back arrow to return to the Inbox. The sample article is `Why the Lock-Keepers Left`.

- [ ] Compare the text with a book in the stock reader at the same size. Does it look too thin, too heavy, too tight, or uneven?
- [ ] Turn pages with taps and swipes in both directions. In dark mode, look for a white flash or traces of the previous page.
- [ ] Read at your usual text size. Check the space above and below the text and the smaller footer near the bottom edge.
- [x] Opened Kindle Quick Settings from the upper-right corner. Brightness and warmth responded, and closing the panel brought back the same page.
- [x] Checked that the article stayed visible beneath Quick Settings while using the stock brightness slider.
- [x] Opened Kindle Quick Settings from the reader menu. The stock Dark Mode switch updated kstack, and All Settings stayed open until we returned.
- [x] Turned six pages in dark mode on the Kindle. The display driver accepted the dark waveform for every turn.
- [x] Opened and closed an image on the Kindle. The page matched afterward.
- [x] Tapped beside an inline picture and turned the page. Tapped inside the picture to open it, then pinched, panned, and used Fit with test touch events on the Kindle.
- [x] Opened a cached chart on the Kindle, then zoomed in. A 2,200 × 2,998 copy sharpened the labels in the same crop.
- [x] Reopened the chart offline and matched the sharp zoom view from the online test. Switched between Dark and Light using the reader's Aa menu.
- [x] Opened a local article from Saved with Wi-Fi off. Checked inline exponents, fractions with underbraces, and equations that span several lines.
- [x] Read two tables in an imported article on the Kindle. Checked repeated headers, author names, and the saved reading position inside a table.
- [ ] Pinch into a real photo or chart. Check how the panel feels as you drag across the image and swipe through the library.
- [x] Changed font size in `Aa` on the Kindle. The simulator also checks that the same reading position survives reflow.
- [x] Tapped beside a footnote number on the Kindle. The note opened, and closing it restored the same page.
- [ ] Try footnotes in a post you read. Are the numbers easy to tap?
- [ ] Quit partway through an article and reopen the test. Does the same page return?

## Live reader and package

Open `kstack` in the Library. Use the laptop sign-in page on the Kindle if Substack does not deliver an email code. Use your own Wi-Fi. The laptop page sends the session cookie across the local network without encryption.

- [x] Opened Inbox, Saved, and History on a signed-in Kindle. Older Inbox and Saved pages loaded, and author names appeared in Saved and History.
- [x] Downloaded a post and reopened it with Wi-Fi off. The text, pictures, and reading position matched. Sleep and wake kept the same page.
- [x] Started with Wi-Fi off and tapped the banner. The Kindle reconnected and refreshed the signed-in Inbox.
- [x] Opened Comments and a reply thread on the Kindle.
- [x] Opened a paid post the account could already read. Reached page nine of nine and reopened it offline at the same spot.
- [x] Opened a picture in a cached paid post with Wi-Fi off. Closing the picture brought back the same page.
- [x] Timed the same cached post on both versions. It opened in about 0.12 seconds on 0.1.2, down from 8 seconds on 0.1.1.
- [x] Opened a post that was not on the Kindle. The list showed “Opening post…” while it loaded.
- [x] Opened For You on the signed-in Kindle, opened one recommendation, and swiped to load more articles.
- [ ] Try For You during normal reading. Check whether the mix of articles is useful.
- [ ] Open a post you have already read right after starting kstack. Does it feel quick while the lists refresh?
- [ ] Use the packaged reader for one day. Note any slow page turns, visible traces, missed taps, or places where you lose your position.
