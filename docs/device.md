# Kindle test results

## Device

The test device is a 12th-generation Kindle Paperwhite with firmware 5.20.2. The device tree reports MT8113 Bellatrix. The firmware calls the device Sangria. The serial starts with `GR733X`.

| Item | Reading |
|---|---|
| Kernel | `Linux kindle 5.15.41-lab126 #1 SMP PREEMPT Tue Oct 27 17:54:29 UTC 2026 armv7l GNU/Linux` |
| CPU and memory | 2 CPUs, 979,852 KiB of RAM |
| Framebuffer, the memory that holds screen pixels | `/dev/fb0`, 1272 × 1696 pixels, 1272 bytes per row, 8 bits per pixel, rotation 0 |
| Virtual framebuffer | 1272 × 3392 pixels, offset 0,0 |
| Touch | `fts_ts` at `/dev/input/event1`. X runs from 0 to 1272. Y runs from 0 to 1696. |
| Other inputs | `bd71828-pwrkey` at `event0` and `kindle-input-pt` at `event2` |
| Free space | 11.0 GiB on `/mnt/us` and 379 MiB on `/var/local` at the start of the test |
| Tools | `kpm`, `fbink`, `fbdepth`, and `input_scan` in `/var/local/kmc/bin` |

Bookerly has Regular, Italic, Bold, and BoldItalic faces. Amazon Ember has Regular, Medium, Bold, and Heavy faces and their italic forms. The directory also contains Atkinson Hyperlegible Next, Baskerville, Caecilia, Futura, Helvetica, OpenDyslexic, Palatino, and Noto faces. The probe uses the system Bookerly and Amazon Ember files.

## Display

The launcher gives the Kindle Library two seconds to finish returning to Home. It then stops the status bar and opens a blank Kindle webview. Starting the webview too early lets Home come back over kstack.

The webview can still repaint after it opens. kstack places an empty X11 window above it to block that repaint. The window draws nothing of its own. kstack takes the touchscreen and writes straight to the framebuffer. It hides the window during sleep so the Kindle can show its screensaver. On wake it puts the window back and redraws. If kstack dies, X11 removes the window when the connection closes.

The Kindle accepted all eight waveform requests in the display test. A waveform controls how the e-ink panel changes its pixels.

Test A inverts pixels in the app. Test B sends normal pixels and asks the display driver to invert them. The driver accepted grayscale mode 2 for B. Both tests render the same text and controls. The test card uses a photo from [NASA's Apollo 17 mission](https://commons.wikimedia.org/wiki/File:The_Earth_seen_from_Apollo_17.jpg).

The launcher returned to the stock home app after an Exit tap and after `SIGKILL` stopped the display test. The status bar restarted, grayscale returned to 1, and the driver flag for fast updates returned to its original value. The same test process survived a sleep and wake cycle. It released the touchscreen on sleep and drew the page again after wake.

Before the launcher added the wait, an SSH test submitted the first display test frame in about 1.29 seconds. The blank webview took 990 ms, and the binary took 297 ms. The wait now adds two seconds. The time from a physical Library tap to visible ink is still unknown.

The USB link stayed up during the tests. The display test exits if the Kindle reports `usbConfigured`. Whether plugging in a cable takes away `/mnt/us` is still unknown.

## Substack sign-in

The static Rust probe reached Substack over HTTPS on the Kindle. Substack returned a successful JSON response to one email sign-in request. No matching code or link appeared in the mailbox during the test. The cause is unknown.

Use the laptop handoff as the first route for the live reader. The email route needs another test before kstack can rely on it.

## Owner test

Open `kstack display test` from the Kindle Library. The test card opens first. Tap `Try A` to open A. Tap the text or `Next` to turn a page. Tap `Try B` to switch to B.

1. Can you count 16 distinct grey steps on the test card?
2. Turn ten pages on A, then ten on B. Which leaves fewer traces of the previous page? Which feels faster?
3. Tap the buttons on each. Does the press show up immediately on A? On B?
4. Put the Kindle to sleep and wake it. Is kstack still there, and is the page clean?
5. Tap Exit. Are you back on the normal home screen, with the status bar?
