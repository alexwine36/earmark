---

title: FAQ
description: Common questions about running and using Earmark.
---

## Is Earmark ready to use?

It runs, and it's early: expect rough edges, and changes between minor versions before 1.0. [What's new](../releases/) says what changed in each release and what to do when you upgrade.

## Does it send my books anywhere?

No. Matching the audiobook to the text (speech-to-text with whisper.cpp) runs on your server. The only download is the speech model, from Hugging Face, the first time a book is processed. It's kept in the data folder after that.

## Does it need a GPU?

No. The published image runs on any recent x86-64 CPU with AVX2. A GPU or AVX-512 speeds processing up: [build the image yourself](../install/#building-the-image-yourself) for them.

## What if I have only the ebook, or only the audiobook?

It's still one book in the library: you can read the ebook or play the audiobook. Switching between them needs both, matched by [processing](../library/#processing).

## Why doesn't my book show up?

Earmark reads only the [supported files](../library/#supported-files): EPUB ebooks and M4B, MP3 and other common audio. PDF, MOBI and AZW3 ebooks aren't read, and neither are DRM-protected audiobooks, such as Audible's AAX and AAXC. Convert the book to a supported format without DRM, outside Earmark. A new book shows up after the next scan, every 5 minutes by default.

## What happens when a switch lands in the wrong place?

When Earmark is sure of a paragraph, the switch lands right on it. When it's close but not sure, it starts a little early and a bar offers **Earlier** and **Later** to step a paragraph at a time. A part that isn't synced yet starts at the last sure point before it, and says so.

## Can I use it on my phone?

Yes, in the phone's browser. The player works from the lock screen, a headset and media keys.

## Signing in keeps coming back to the sign-in page

`PUBLIC_URL` is an `https://` address, and you opened Earmark over plain `http://` (a LAN address, say), so the browser dropped the secure session cookie. Open it at `PUBLIC_URL`, or leave `PUBLIC_URL` unset for plain http on a LAN. [Sign-in](../sign-in/#behind-a-reverse-proxy) has the details.

## Port 8080 is already taken

Change the host side of `ports` in `compose.yaml`, such as `"8081:8080"`, and open that port instead.

## I forgot the admin password

`docker exec -it earmark earmark-server reset-password <username>` prints a new one. [Sign-in](../sign-in/#locked-out) has more.
