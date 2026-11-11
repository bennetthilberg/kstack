# Preview status

The package installs on the Kindle Paperwhite with KPM 0.2.4. The Kindle has a display test, a fixture reader, and the live reader. The [Kindle checklist](checklist.md) tracks checks that need a person at the device.

| Milestone | Result |
|---|---|
| Display and sign-in probes | The display test returned to the Kindle home screen after an Exit tap and a forced kill. The owner comparison of the two dark modes is pending. |
| Library screens | The Mac renderer draws seven library screens in both themes. The pixel tests cover all 14 images. |
| Reader | The simulator opens the sample article and 39 public Substack fixtures. Tests cover pagination, footnotes, and position restore. The reader layouts still differ from the mockups in some line breaks and spacing. |
| Kindle reader | The Kindle reopened the fixture to the same pixels after quitting and waking. A forced kill restored the stock home screen. The one-hour trial and physical display checks are pending. |
| Live Substack | On a signed-in Kindle, Inbox and Saved loaded older pages as the reader swiped. History loaded from Substack. Saved and History showed the author when Substack supplied one. |
| Comments, state, and downloads | The signed-in Kindle opened comments and a reply thread, downloaded an article with images, and reopened to the same pixels and reading position with Wi-Fi off. Sleep and wake kept the same page. The paid samples returned previews. Account changes were left off during this test. |
| Package | KPM installed, uninstalled, and reinstalled the package. The reading state file kept the same contents. The one-day trial is pending. |

## Timing and compatibility

The Kindle submitted the first fixture frame in about 300 to 530 ms after the font cache was ready. These runs missed the 300 ms binary-start budget. The first font scan took longer. The test uses an SSH launch of the Library script, so it does not measure the time from a physical tap to visible ink.

The live reader, fixture reader, and display test all stayed open after the Kindle's Library runner launched them. Exit in the live reader and display test returned to Home with the status bar.

On the Paperwhite, the live sign-in QR code decoded from the framebuffer on repeated launches and after sleep and wake. The live reader, fixture reader, and display test kept every pixel through stock redraws. A forced stop of the fixture reader removed the cover and returned to Home.

Normal reading margins now leave about 3% of the screen width on each side. The Kindle test checked the text on an article page, and the gear in the main menu opened Settings.

KPM 0.2.4 sometimes fails to resolve a same-version local reinstall while the package is present. Uninstall and install worked on this device. A real uninstall clears the Substack session. It keeps the local reading data.

The preview uses software dark by default. The Diagnostics screen lets you try driver dark. Use the display test to compare the two modes on the panel.
