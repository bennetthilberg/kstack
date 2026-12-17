# Preview status

The package installs on the Kindle Paperwhite with KPM 0.2.4. The Kindle has a display test, a fixture reader, and the live reader. The [Kindle checklist](checklist.md) tracks checks that need a person at the device.

| Milestone | Result |
|---|---|
| Display and sign-in probes | The display test returned to the Kindle home screen after an Exit tap and a forced kill. The owner comparison of the two dark modes is pending. |
| Library screens | The Mac renderer draws eight library screens in both themes. The pixel tests cover all 16 images. |
| Reader | The simulator opens the sample article and 39 public Substack fixtures. Tests cover pagination, footnotes, and position restore. The reader layouts still differ from the mockups in some line breaks and spacing. |
| Kindle reader | The Kindle reopened the fixture to the same pixels after quitting and waking. Five sleep and wake cycles in a 79-second exercise kept the same page through stock redraws. A forced kill restored Home and its status bar. The one-hour trial and physical display checks are pending. |
| Live Substack | Inbox, Saved, and History loaded on a signed-in Kindle. The Kindle opened a paid article using the account's existing access, reached page nine of nine, and reopened the last page offline. |
| Comments, state, and downloads | The signed-in Kindle opened comments and a reply thread, downloaded an article with images, and reopened to the same pixels and reading position with Wi-Fi off. Sleep and wake kept the same page. Account writes were left off during these tests. |
| Package | The first package passed install, uninstall, and reinstall. KPM 0.2.4 rejected the local update to 0.1.1. The in-place install hook replaced the package files and kept the same session, reading state, and cached lists. The one-day trial is pending. |

## Timing and compatibility

The new Library handoff submitted the first fixture frame in 2.2 to 3.3 seconds, down from 3.6 to 4.8 seconds. It no longer opens a webview. The slowest launch still missed the three-second target. Loading and laying out extra fixture articles took 669 ms from binary start in the last timing run. That run is separate from opening the live Inbox from disk.

The Kindle timing run measured 20–28 ms for forward article turns, 29–40 ms for back turns, 44–54 ms for list turns, and 66 ms to change font size. The full paid post took 489 ms from the worker handing the response to the reader until the first frame was submitted. The app peaked near 20 MB of resident memory in the fixture run. The binary is about 8.4 MB.

In 0.1.2, a post on the Kindle can open while the lists refresh. kstack also groups its writes when it saves History and other local data. The same cached post took a median of 116 ms from tap release to the first reading frame, down from 8,033 ms on 0.1.1. Each version ran three times on the same Kindle just after startup.

These times stop when the display driver gets the frame. They do not measure when the ink has settled. To record timings for a new fixture run, set `KSTACK_TIMINGS=1` when launching `/mnt/us/kstack/launch.sh --reader`.

The live reader, fixture reader, and display test all stayed open after the Kindle's Library runner launched them. Exit in the live reader and display test returned to Home with the status bar.

After starting with Wi-Fi off, tapping the banner turned it back on. kstack waited for the Kindle to connect and then refreshed the signed-in Inbox.

On the Paperwhite, the live sign-in QR code decoded from the framebuffer on repeated launches and after sleep and wake. The live reader, fixture reader, and display test kept every pixel through stock redraws. A forced stop of the fixture reader removed the cover and returned to Home.

Normal reading margins now leave about 3% of the screen width on each side. The Kindle test checked the text on an article page, and the gear in the main menu opened Settings.

A tap beside a footnote number now opens the note. The Kindle test tapped outside the number and checked that closing the note brought back the same page.

In 0.1.3, the reading page uses less space at the top and bottom. The progress labels are smaller and sit just above the bottom edge. The upper-right corner opens Kindle Quick Settings, and the reader comes back when the panel closes.

In 0.1.4, the article stays visible beneath Quick Settings once the panel opens. The Kindle test matched the exposed part of the page before and after opening the panel, changed the brightness, and returned to the same reading page.

The For You tab on the signed-in Kindle loaded seven articles in its first batch. A recommendation opened in the reader, and a swipe added more articles in the order Substack sent them.

In 0.1.5, the library header opens search. The signed-in Kindle paged through Substack post results and the Construction Physics archive. Back from a post kept the same query and result page. With Wi-Fi off, Library search found and opened the same cached post. The update kept the Kindle's original sign-in, lists, and reading position.

In 0.1.6, only the drawn picture opens the photo viewer. A two-finger pinch zooms in, a drag pans, and a tap outside brings back the reading page. The footer text is slightly larger with more room above the progress bar. Pressing a library row changes it by one gray level, and the tint clears when a swipe starts. The Kindle checks used a sample article and left the live reading state and sign-in intact.

In 0.1.7, the viewer uses the on-page image when it opens and fetches a larger copy in the background when zoom needs more pixels. The larger copy stays in a separate cache. On the Kindle, opening a cached chart submitted the first frame in about 120 ms. The chart sharpened in place once the 2,200 × 2,998 copy arrived.

In 0.1.8, imported Markdown articles appear under Saved and work offline. The Kindle test opened a local article with 258 formulas and checked inline math and all three display equations in dark mode. The layout check counted every formula across all text sizes and margins.

In 0.1.9, table cells wrap and keep their text styles. The reader repeats column headings on each page of a table. The Kindle test opened an imported article offline and resumed on the same page of a four-column table.

In 0.1.10, holding a word shows its definition from an offline Wiktionary file, and kstack pulls articles from a site you run yourself. On the Kindle, the card opened while the finger was still down, including with a finger that wobbled by a few pixels. It stayed clear of the word at the top, middle, and bottom of the page. Lookups of possessives, contractions, abbreviations, words split by a line break, and words joined by a dash all found the right entry, and a made-up word showed “No definition found.” Two articles added on the site appeared under Saved after a launch with Wi-Fi on, and one removed on the site disappeared on the next sync. The footnote card also wraps inside its margins again.

Use the [in-place update instructions](../README.md#install) if KPM rejects the local package while kstack is already installed. A real uninstall clears the Substack session and keeps the local reading data.

The reader uses driver dark by default. The Diagnostics screen lets you switch to software dark. Use the display test to compare the two modes on the panel.
