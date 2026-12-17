# kstack

kstack is a native Substack reader for a jailbroken Kindle Paperwhite. The current package is a preview for firmware 5.20.2. Use the [Kindle checklist](docs/checklist.md) to record what you see on the device.

## Install

Build the ARM package on the Mac.

```sh
rustup target add armv7-unknown-linux-musleabihf
scripts/pack.sh
```

Copy `out/kstack.kpkg` to the root of the Kindle drive. On the Kindle, run the following command.

```sh
/var/local/kmc/bin/kpm -y install file:///mnt/us/kstack.kpkg
```

Open `kstack` in the Kindle Library. The Kindle must support `kindlehf`. The package includes its fallback fonts in the binary.

If KPM 0.2.4 reports a dependency graph error while updating a copy that's already installed, exit kstack. Run the install hook from the new package you built:

```sh
(
    set -e
    stage=$(mktemp -d)
    trap 'rm -rf "$stage"' EXIT
    tar -xzf /mnt/us/kstack.kpkg -C "$stage"
    cd "$stage"
    sh install.sh upgrade
)
```

This replaces the app files and keeps your sign-in and reading data. KPM still lists the old package version; kstack shows the running version in Settings.

## Sign in

Open the laptop address shown on the Kindle from a computer on the same Wi-Fi. Follow the instructions on that page. The browser sends the Substack session cookie to the Kindle over local HTTP without encryption. Use a network that you trust.

If the Kindle can receive an email code, use `Use email instead`. If the laptop page is unreachable, put the cookie value in `kstack/session.txt` on the Kindle drive. Reopen kstack. It removes that file after Substack accepts the session and the Kindle saves it.

## Read

Tap a post to open it. Tap the left quarter of a reading page to go back. Tap the rest of the page to go forward. Tap the top edge to open the reader controls. Tap `Aa` to change text, layout, brightness, or warmth.

Tap a picture to open it. Pinch to zoom and drag to see a different part. Use **2×** for a quick zoom or **Fit** to see the whole picture. Tap outside the picture or use the back arrow to return to the same page.

When you zoom, kstack can load a sharper copy in the background. It uses the copy it has while the sharper one loads. Once cached, the sharper copy is available offline.

Tap the upper-right corner of a reading page to open Kindle Quick Settings. You can also find it in the reader's three-dot menu. The article stays visible beneath the panel. Close the panel to return to the page.

Hold a word for about half a second to see its definition. The card opens while your finger is still down and never covers the word. Swipe sideways on the card, or tap its page count, to see more meanings. Tap the page or swipe down to close it. This needs the [dictionary file](#dictionary).

Swipe left or up to go forward. Swipe right or down to go back. Long-press a library row to open its menu. To exit, use `Exit kstack` in the three-dot menu.

Dark page turns use the Kindle driver's dark refresh. The full refresh interval in Settings applies to light mode.

To turn on dark mode, tap near the top center of an article and open **Aa**. Under **Text**, find **Theme** and choose **Dark**. kstack remembers this choice for the reader and library.

Open **For You** to find articles from Substack's recommendations. Swipe for more, or choose Refresh from the three-dot menu to get a fresh list.

## Search

Tap the magnifying glass beside the three-dot menu. Choose **Posts**, **Publications**, or **Library**, type a query, then tap **Search**. Tap a publication to browse its latest posts. Swipe or use the arrows to turn result pages. Back takes you from an article to the same results page.

**Library** searches titles, writers, publication names, and subtitles in the lists kstack has loaded. With Wi-Fi off, it shows the posts you can open on the Kindle. Recent searches stay on the Kindle for as long as kstack is open.

## Import a document

With `uv`, Tectonic, and Poppler installed, build an article folder from a UTF-8 Markdown file. Use `$…$` for math in a sentence. Put `$$…$$` on its own line for a display equation, with a blank line before and after.

```sh
uv run scripts/import-markdown.py notes.txt out/imports --title "My notes" --author "Jane Doe"
```

The author is optional. Copy the numbered folder into `kstack/data/imports` on the Kindle drive. Reopen kstack and find the article under **Saved**. The article and its equations work offline.

## Add articles from the web

kstack can pull articles from a small site you run yourself. The site in `web/` is a Cloudflare Worker with a D1 database. You paste a link or text, Claude formats it, and the article lands under **Saved** the next time kstack starts or refreshes its lists with Wi-Fi on. Removing an article on the site removes it from the Kindle on the next sync.

Deploy the site from `web/`. First copy `wrangler.example.jsonc` to `wrangler.jsonc` and change the route to a domain you own. Git ignores `wrangler.jsonc`, so your domain and database id stay out of the repository.

```sh
npm install
cp wrangler.example.jsonc wrangler.jsonc          # then set your route
npx wrangler d1 create kstack                     # put the id it prints in wrangler.jsonc
npx wrangler d1 execute kstack --remote --file schema.sql
npx wrangler secret put ANTHROPIC_API_KEY
npx wrangler secret put SITE_PASSWORD             # what you type to sign in
npx wrangler secret put SESSION_KEY               # any long random string
npx wrangler secret put AGENT_TOKEN               # for scripts that add articles
npx wrangler secret put KINDLE_TOKEN              # the Kindle's read-only token
npx wrangler deploy
```

Tell the Kindle where the site is. Put this in `/var/local/kstack/feed.json` on the Kindle, with the same value you gave `KINDLE_TOKEN`:

```json
{ "url": "https://ks.example.com", "token": "the Kindle token" }
```

The Kindle token can only read the feed. It can't add or remove anything. Without this file kstack never contacts the site.

## Dictionary

The definitions come from the English [Wiktionary](https://en.wiktionary.org), by way of the [kaikki.org](https://kaikki.org/dictionary/English/) extract. Wiktionary text is licensed CC BY-SA 4.0, and the card names it as the source. Download the extract and build the file kstack reads:

```sh
curl -LO https://kaikki.org/dictionary/English/kaikki.org-dictionary-English.jsonl.gz
python3 scripts/build-dictionary.py kaikki.org-dictionary-English.jsonl.gz out/dictionary.kdict
```

Copy `out/dictionary.kdict` into the `kstack` folder on the Kindle drive. The download is about 510 MB and the finished file about 33 MB, with a little over a million words. It isn't part of the package, so an update leaves it in place. `scripts/deploy.sh` copies it over SSH when the Kindle's copy is missing or a different size. Without the file, holding a word does nothing.

## Uninstall

Exit kstack before you run the uninstall command.

```sh
/var/local/kmc/bin/kpm -y uninstall kstack
```

The uninstall removes the Library tile and clears the session from the Kindle. The reading data and the dictionary stay in the `kstack` folder so you can reinstall and pick up where you left off. The feed settings in `/var/local/kstack/feed.json` also stay. Delete that file if you want the Kindle token off the device.

## Run on the Mac

Start the simulator with the included sample article.

```sh
cargo run -p sim --bin kstack-sim
```

Use the mouse as a finger. Use the arrow keys to turn reader pages, and press Escape to go back. Press T to switch themes. Hold the mouse on a word for half a second and let go to look it up, if `out/dictionary.kdict` exists. If you have public Substack samples in `fixtures/`, pass `-- --fixtures fixtures/` to add them to the Inbox.
