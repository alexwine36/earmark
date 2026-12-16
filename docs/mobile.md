# Mobile (iOS, Tauri 2)

The spike for #93: can the shared screens run as an iOS app, keep an audiobook playing in the background with lock-screen controls, and stream and download audio without a token in a URL? Each question below has what was run, on what, and what happened.

**Setup used:** Xcode 27.3, Tauri 2.12 (CLI 2.13), Rust 1.100.1, iPhone 18 Pro simulator on iOS 27.2, and an iPhone 17 Pro (device section below). The server was a local `earmark-server` on this Mac (`PORT=8093`) with public-domain books in a scratch folder: *The Gift of the Magi* (Project Gutenberg EPUB 7256 and the LibriVox recording `giftofmagi`, one 13-minute MP3), and the same recording cut into two files with ffmpeg ("A Christmas Two-Parter", audiobook only, part 1 = 60 s) to test the move from one file to the next.

## How the app is built

- `apps/mobile`: Vite + React, no router. `src/main.tsx` holds the first-run screen, then the library, book page, reader and player, all from `packages/screens`, plus the Appearance settings. Fixing matches stays on the web (the library hides its "Fix matches" link when there's no `onReview`).
- `packages/screens/src/http-client.ts` is the HTTP `DataClient` for both apps: `httpClient(base, onSignedOut)`. The web passes `""` (same origin) and goes to sign in on `signed_out`. The app passes its own protocol's origin and goes back to the first run.
- `apps/mobile/src-tauri/src/lib.rs`: the commands `server`, `connect(url, key)` and `disconnect`, and the `earmark-server://` protocol. The protocol forwards each request to the server with `Authorization: Bearer <key>`.
- `src-tauri/Info.ios.plist` is merged into the generated `Info.plist` by Tauri: `UIBackgroundModes: [audio]` and `NSLocalNetworkUsageDescription`.

### Why a proxy protocol, not `fetch` with a header

The server has no CORS. A page served from `tauri://localhost` calling `http://server:8080` with an `Authorization` header needs a preflight the server doesn't answer. `<img src>` and `<audio src>` can't send the header at all. One custom protocol in Rust solves all of these at once:

- The page asks for `earmark-server://localhost/api/...`. Rust sends the request on to `<server>/api/...` with the key and answers with CORS headers for the page.
- The key never reaches a URL, the page's storage or the server's logs. It sits only in the app's sandbox (`server.json` in the app data dir). **Shortcut:** it moves to the Keychain with real sign-in (below).
- The server's existing bearer support (`auth.rs`, API keys) needed no change. Its CSRF check already lets a bearer request through.

**Range requests and memory.** Tauri's async protocol answers with a whole body (`Response<Vec<u8>>`), not a stream. So the proxy never asks the server for more than 2 MiB at once (`CHUNK`): an open range (`bytes=0-`) or a longer one is cut to 2 MiB before it's sent on, and the server answers `206` with a `Content-Range` that says so. The media element takes a shorter range than it asked for and asks again. In practice WebKit's loader asks for small ranges itself. The proxy log for the 6.4 MB file showed `bytes=0-1`, `bytes=0-7`, then `0-65535`, a jump to the end (`6420480-6420489`, for the duration), then 64 KiB chunks as it played. A request without `Range` (covers, JSON) passes through whole; those are small. The server answers a bare `bytes=0-` with the whole file (6.4 MB in one 206), so without the cut the first request would buffer an entire audiobook file in memory.

## 1. The shared screens against a real server

**Simulator: yes.** The app installed and launched on the iPhone 18 Pro simulator and showed the first-run screen ("Connect to the server": server address, API key). Entering `http://localhost:8093` and a key made with `POST /api/me/keys` loaded the library. From there the book page, the reader and the player all worked: Listen started playback, and the position moved 0:05 → 0:10 in 5 s. Every API call, cover and audio range went through the proxy (each one logged: `/api/auth`, `/api/library`, covers, `/content`, `/map`, `/position`, `/audio/0` ranges, `PUT /position` → 204).

A refused key (the server's `signed_out`, or `/api/auth` without a user) disconnects again and shows why, so a bad key never stays saved. A key revoked later sends the app back to the first run.

How it was driven: Simulator.app isn't installed with this Xcode (only the runtimes), so the simulator ran headless (`xcrun simctl`) and the app was driven through a debug-only test harness (`tauri-plugin-pilot`, added for the run and not committed). Screenshots came from `xcrun simctl io … screenshot`.

**Device:** see "On the iPhone" below.

## 2. Background audio and lock-screen controls

**Answer: the web view is enough. No plugin, no Swift, no AVAudioSession code.** The only native setup is `UIBackgroundModes: [audio]` in `Info.ios.plist`.

What the simulator showed (from the unified log, `xcrun simctl spawn … log show`):

- **Audio session.** WebKit sets it up for the page's `<audio>`: `MediaSessionManageriOS::updateSessionState setting category = MediaPlayback, mode = Default, policy = LongFormAudio`, then `successfully activated AudioSession`.
- **Now Playing (lock screen, Control Center, and the watch/car for free).** WebKit publishes it for the app. mediaremoted logged `setting effectiveBundleIdentifier to <app.earmark.mobile>`, `setting displayName to <Earmark>` and `setting playback state from <Unknown> to <Playing>`. It carried the shared `webPlayer`'s Media Session metadata, the position state (`setPositionState {"duration":802.463,…}`) and the cover as artwork (fetched through the proxy, handed over as `ArtworkMIMEType = image/tiff`).
- **Controls.** `MediaSession::setActionHandler` registered `play`, `pause`, `seekbackward`, `seekforward` and `seekto`, plus previous/next track when the book has more than one chapter (`web-player.ts`). These are what the lock-screen and Control Center buttons call.
- **Background.** The app was sent to the background (another app opened) while playing. After 20 s the position had moved 22 s (0:04 → 0:26).
- **Across files in the background.** With the two-file book, the app went to the background at 0:34 of part 1. After 41 s it was at 0:16 of part 2, and the proxy log showed part 2's ranges being fetched. The JS path (`ended` → next `src` → `play()`) runs in the background.

**What the simulator can't prove.** It didn't suspend the app in the background: runningboard kept it `running-active-NotVisible`. So "keeps playing with the phone locked" has to be seen on a phone. The simulator also can't lock or press lock-screen buttons without Simulator.app.

## 3. Media from another origin, and offline

**Streaming with a bearer token: yes**, through the proxy above. No cookie, no token in the URL, seeking works, and the audio is never held whole in memory.

**Downloading for offline: yes.**
- **Download:** Rust fetches with the header, as the proxy does. For the spike the file was fetched with the same bearer request into the app's data dir (`Application Support/app.earmark.mobile/downloads/2/1.mp3`).
- **Playback:** with the server stopped, `new Audio(<asset:// URL of that file>)` played. This is Tauri's asset protocol, which answers ranges itself. Seeking to 5:00 landed at 302.9 s, and in the background it went on to 324.2 s 21 s later.
- **What shipping it takes:** the `protocol-asset` feature, `app.security.assetProtocol` scoped to `$APPDATA/downloads/**`, a download command that streams to disk (reqwest's `stream` feature, so a 200 MB book isn't held in memory), and `createPlayer` choosing the local file when it exists. That is the Downloads work in docs/ux.md "Offline (mobile)". It isn't in this PR, because nothing would call it yet.

## On the iPhone

_Pending: filled in from the device run._

## Real sign-in (#92) and the seam

The app's only auth seam is `connect(url, token)` in Rust: whatever produces a bearer token calls it, and the proxy sends it. For AO's planned flow (`/api/auth/mobile/start` → `earmark://auth?code=…` → `/api/auth/mobile/token`):

- **System browser:** ASWebAuthenticationSession. No official Tauri plugin wraps it yet. `tauri-plugin-opener` opens Safari, but then the return comes back as a deep link. The small native piece would be a Swift plugin (`tauri::plugin` with an iOS `Plugin` class) calling `ASWebAuthenticationSession` with callback scheme `earmark`: about 60 lines of Swift plus about 30 of Rust.
- **Deep link:** `tauri-plugin-deep-link`, registering the `earmark` URL scheme (`CFBundleURLTypes`). The app's own protocol is named `earmark-server` so the two never collide.
- **Tokens:** the Keychain, through a Keychain plugin (`tauri-plugin-keychain` / `tauri-plugin-secure-storage`, community), or about 40 lines of Swift with `SecItemAdd`. `server.json` then keeps only the URL.
- **Refresh on 401:** in the proxy. On a `401` it refreshes once with the refresh token, retries the request, and saves both new tokens (refresh rotates them). The page never sees it. Only a failed refresh returns `signed_out`, which takes the app back to the first run.

## Running it

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cd apps/mobile
bunx tauri ios build --debug --target aarch64-sim      # simulator build (needs Xcode's iOS platform: xcodebuild -downloadPlatform iOS)
xcrun simctl install booted src-tauri/gen/apple/build/arm64-sim/Earmark.app
APPLE_DEVELOPMENT_TEAM=<team id> bunx tauri ios build --debug --target aarch64   # device
xcrun devicectl device install app --device <udid> src-tauri/gen/apple/build/arm64/Earmark.ipa
```

The team ID comes only from `APPLE_DEVELOPMENT_TEAM`. A device build writes it into `gen/apple/…/project.pbxproj`; drop those `DEVELOPMENT_TEAM` lines before committing. The server listens on every interface, so the phone reaches it at the Mac's LAN address. The phone asks once for local-network access.

CI: the gated `mobile` job runs biome, `tsc` and `cargo fmt --check` for the app. Neither an iOS build nor the Rust tests run there (Tauri needs the iOS SDK or a desktop web view to compile). Run `cargo test` in `apps/mobile/src-tauri` locally.
