# Mobile (iOS, Tauri 2)

The spike for #93: can the shared screens run as an iOS app, keep an audiobook playing in the background with lock-screen controls, and stream and download audio without a token in a URL? Each question below has what was run, on what, and what happened.

**Setup used:** Xcode 27.3, Tauri 2.12 (CLI 2.13), Rust 1.100.1, an iPhone 18 Pro simulator on iOS 27.2, and an iPhone 17 Pro over USB, signed with a free personal team ("On the iPhone" below). The server was a local `earmark-server` on this Mac (`PORT=8093`) with public-domain books in a scratch folder: *The Gift of the Magi* (Project Gutenberg EPUB 7256 and the LibriVox recording `giftofmagi`, one 13-minute MP3), and the same recording cut into two files with ffmpeg ("A Christmas Two-Parter", audiobook only, part 1 = 60 s) to test the move from one file to the next.

## How the app is built

- `apps/mobile`: Vite + React, no router. `src/main.tsx` holds the first-run screen, then the library, book page, reader and player, all from `packages/screens`, plus the Appearance settings. Fixing matches stays on the web (the library hides its "Fix matches" link when there's no `onReview`).
- `packages/screens/src/http-client.ts` is the HTTP `DataClient` for both apps: `httpClient(base, onSignedOut)`. The web passes `""` (same origin) and goes to sign in on `signed_out`. The app passes its own protocol's origin and goes back to the first run.
- `apps/mobile/src-tauri/src/lib.rs`: the sign-in commands (`pair`, `browser`, `finish`, `keep`, `discard`, `disconnect`; see "Signing in" below) and the `earmark-server://` protocol. The protocol forwards each request to the server with `Authorization: Bearer <access token>`, and refreshes the tokens.
- `src-tauri/Info.ios.plist` is merged into the generated `Info.plist` by Tauri: `UIBackgroundModes: [audio]` and `NSLocalNetworkUsageDescription`.

### Why a proxy protocol, not `fetch` with a header

The server has no CORS. A page served from `tauri://localhost` calling `http://server:8080` with an `Authorization` header needs a preflight the server doesn't answer. `<img src>` and `<audio src>` can't send the header at all. One custom protocol in Rust solves all of these at once:

- The page asks for `earmark-server://localhost/api/...`. Rust sends the request on to `<server>/api/...` with the key and answers with CORS headers for the page.
- The tokens never reach a URL, the page's storage or the server's logs. They sit in Rust's memory and the Keychain.
- The server's existing bearer support (`auth.rs`, API keys) needed no change. Its CSRF check already lets a bearer request through.

**Range requests and memory.** Tauri's async protocol answers with a whole body (`Response<Vec<u8>>`), not a stream. So the proxy never asks the server for more than 2 MiB at once (`CHUNK`): an open range (`bytes=0-`) or a longer one is cut to 2 MiB before it's sent on, and the server answers `206` with a `Content-Range` that says so. The media element takes a shorter range than it asked for and asks again. In practice WebKit's loader asks for small ranges itself. The proxy log for the 6.4 MB file showed `bytes=0-1`, `bytes=0-7`, then `0-65535`, a jump to the end (`6420480-6420489`, for the duration), then 64 KiB chunks as it played. A request for a book's audio (`/api/books/{id}/audio/{n}`) always goes with a range: one without `Range` is sent as `bytes=0-` and cut like any other, and a suffix range (`bytes=-N`, the last N bytes) is capped at 2 MiB too. Other requests without `Range` (covers, JSON, EPUB assets) pass through whole; those are small. The server answers a bare `bytes=0-`, or no `Range` at all, with the whole file (6.4 MB in one body), so without the cut one request could hold an entire audiobook file in memory. The proxy's HTTP client gives up after 10 s without a connection, or 30 s without a byte, and answers `502 unreachable`, so a server that stops answering doesn't hang the player.

**Content Security Policy.** The page may load only its own files, and talk only to the IPC channel and `earmark-server:` (both spellings: `earmark-server://localhost` on iOS, `http://earmark-server.localhost` on Android and Windows). Images take `data:` and `blob:` too, and styles may be inline (`'unsafe-inline'` for `style-src` only, which Tauri leaves alone; the UI sets inline styles such as the tint). Checked in the simulator under the policy, with no violation reported: covers, the API, the reader, and audio metadata through the proxy.

## 1. The shared screens against a real server

**Simulator: yes.** The app installed and launched on the iPhone 18 Pro simulator and showed the first-run screen ("Connect to the server": server address, API key). Entering `http://localhost:8093` and a key made with `POST /api/me/keys` loaded the library. From there the book page, the reader and the player all worked: Listen started playback, and the position moved 0:05 → 0:10 in 5 s. Every API call, cover and audio range went through the proxy (each one logged: `/api/auth`, `/api/library`, covers, `/content`, `/map`, `/position`, `/audio/0` ranges, `PUT /position` → 204).

A refused key (`/api/auth` without a user, or an error) disconnects again and shows why, so a bad key never stays saved. A key revoked or expired later (the server's `401 bad_key`) sends the app back to the first run, as `signed_out` does on the web.

How it was driven: Simulator.app isn't installed with this Xcode (only the runtimes), so the simulator ran headless (`xcrun simctl`) and the app was driven through a debug-only test harness (`tauri-plugin-pilot`, added for the run and not committed). Screenshots came from `xcrun simctl io … screenshot`.

**Device: yes.** See "On the iPhone" below.

## 2. Background audio and lock-screen controls

**Answer: the web view is enough. No plugin, no Swift, no AVAudioSession code.** The only native setup is `UIBackgroundModes: [audio]` in `Info.ios.plist`.

What the simulator showed (from the unified log, `xcrun simctl spawn … log show`):

- **Audio session.** WebKit sets it up for the page's `<audio>`: `MediaSessionManageriOS::updateSessionState setting category = MediaPlayback, mode = Default, policy = LongFormAudio`, then `successfully activated AudioSession`.
- **Now Playing (lock screen, Control Center, and the watch/car for free).** WebKit publishes it for the app. mediaremoted logged `setting effectiveBundleIdentifier to <app.earmark.mobile>`, `setting displayName to <Earmark>` and `setting playback state from <Unknown> to <Playing>`. It carried the shared `webPlayer`'s Media Session metadata, the position state (`setPositionState {"duration":802.463,…}`) and the cover as artwork (fetched through the proxy, handed over as `ArtworkMIMEType = image/tiff`).
- **Controls.** `MediaSession::setActionHandler` registered `play`, `pause`, `seekbackward`, `seekforward` and `seekto`, plus previous/next track when the book has more than one chapter (`web-player.ts`). These are what the lock-screen and Control Center buttons call.
- **Background.** The app was sent to the background (another app opened) while playing. After 20 s the position had moved 22 s (0:04 → 0:26).
- **Across files in the background.** With the two-file book, the app went to the background at 0:34 of part 1. After 41 s it was at 0:16 of part 2, and the proxy log showed part 2's ranges being fetched. The JS path (`ended` → next `src` → `play()`) runs in the background.

**What the simulator couldn't prove** (it never suspended the app, and it can't lock or press lock-screen buttons without Simulator.app), the iPhone did. See below.

## 3. Media from another origin, and offline

**Streaming with a bearer token: yes**, through the proxy above. No cookie, no token in the URL, seeking works, and the audio is never held whole in memory.

**Downloading for offline: yes.**
- **Download:** Rust fetches with the header, as the proxy does. For the spike the file was fetched with the same bearer request into the app's data dir (`Application Support/app.earmark.mobile/downloads/2/1.mp3`).
- **Playback:** with the server stopped, `new Audio(<asset:// URL of that file>)` played. This is Tauri's asset protocol, which answers ranges itself. Seeking to 5:00 landed at 302.9 s, and in the background it went on to 324.2 s 21 s later.
- **What shipping it takes:** the `protocol-asset` feature, `app.security.assetProtocol` scoped to `$APPDATA/downloads/**`, a download command that streams to disk (reqwest's `stream` feature, so a 200 MB book isn't held in memory), and `createPlayer` choosing the local file when it exists. That is the Downloads work in docs/ux.md "Offline (mobile)". It isn't in this PR, because nothing would call it yet.

## On the iPhone

**Setup.**
- iPhone 17 Pro over USB, volume at 0. Signed with the personal team already on this Mac (`APPLE_DEVELOPMENT_TEAM`), installed with `xcrun devicectl device install app`.
- The server address and key went in with `xcrun devicectl device copy to … --domain-type appDataContainer`. That's the same `server.json` the first-run screen writes, so nobody typed a key on the phone; the first-run screen itself was tested in the simulator.
- The server was this Mac at its LAN address.
- The user did the physical steps. I read the phone's log (`idevicesyslog`, filtered to the app, WebKit media and MediaRemote) and the server's saved position.

The book was "A Christmas Two-Parter" (part 1 = 60 s, part 2 = 12:22).

| Check | Result | Evidence |
|---|---|---|
| Opens against the server, library and book page | yes | the user saw the library and played the book |
| Plays with the phone locked, about 2 min, across the file boundary | yes | the lock screen showed the title with the time moving. WebKit's Now Playing updates went on while locked (`now = 116.9` at 15:06:33 → `164.8` at 15:07:21 → `209.4` at 15:08:06). The server's saved position was in part 2 (`ms: 271911`, chapter "02 - Part 2") |
| Not suspended while playing | yes | runningboard only ever reported `running-active-NotVisible` for the app while locked, never suspended. WebKit's GPU process holds a `MediaPlayback` assertion for the app (`isPlayingProcessAssertionMediaPlaybackForHostProcess`) |
| Audio session | as in the simulator | `setting category = MediaPlayback, mode = Default, policy = LongFormAudio` |
| Lock-screen pause, play, skip back, skip forward, scrub | all responded | the user's report. The log shows the position jumping with each (`209.4` → `141.1` → `65.9` → `73.1` …) and `isPlaying = false` on each pause |
| Previous/next chapter buttons | registered | `setActionHandler … adding previoustrack / nexttrack` (two chapters), with `play`, `pause`, `seekbackward`, `seekforward`, `seekto` |
| Now Playing duration | the whole book | `duration = 802.341` (both files): `webPlayer`'s position state is book-wide, not per file |
| Control Center shows the same player; pausing there shows paused in the app at the same spot | yes | the user's report |
| Siri pauses, then playback resumes after dismissing it | yes | the user's report |
| Disconnecting headphones pauses | yes | the user's report |
| Position saved to the server during and after the locked session | yes | `PUT /position` about every 10 s while playing, locked or not: `ms` 271911 → 281950 → 301767 → 352965 |

**Not shown:** whether the final pause (step 7, just before the app was swiped away) reached the server as `pausedAt`. The log capture had stopped by then, and the last save (`ms: 352965`) has `pausedAt: null`, which a save while playing also has. The resume rewind still works without it: it counts from `updatedAt` when `pausedAt` is missing (`useResumeRewind`). Likely cause: the save on page hide is a `fetch` with `keepalive` to `earmark-server:`, and WebKit probably keeps a keepalive request alive past the page only for HTTP(S): a request to a custom scheme is answered by the app's own process, which iOS suspends or kills with the page. Not tested. A follow-up for the offline and sync work: save the position from Rust (it outlives the page in the background) or queue it and send it on the next start.

**Needed on the phone:** a free personal team is enough to sideload (the app runs for 7 days, then needs a reinstall). The phone needs Developer Mode on and must be unlocked for the install. On first launch iOS may ask to trust the developer profile (Settings › General › VPN & Device Management) and to allow local-network access.

### Safe area

The first device run found the library's header (the Settings button) under the status bar and Dynamic Island, where it couldn't be tapped. The app's page asks to cover the whole screen (`viewport-fit=cover`), and nothing kept the content clear.

The fix is in the shared layout, so the web app on an iPhone gets it too:
- `viewport-fit=cover` in both apps' viewport meta.
- The `env(safe-area-inset-*)` values as `body` padding (`packages/ui` `globals.css`).
- The reader and the player as a `fullscreen-safe` layer, so their background runs under the status bar while their content stays clear.
- Sheets inset by the safe area.

Every inset is 0 on a computer, so desktop doesn't change.

**Checked:** in the simulator (portrait: library header, player, reader; the headless simulator can't rotate), and by the user on the iPhone, upright and sideways: the library's Settings button, the reader's contents sheet and the player were all clear and tappable.

## Open items

- **The final pause's `pausedAt`** (above, "On the iPhone"): queue or send it from Rust, with the offline and sync work.

## Signing in (#92, #99)

The first-run screen offers **Scan QR code** and **Sign in with the browser** (the server's address). The spike's pasted API key and `server.json` are gone.

- **QR code.** Settings › Devices › Connect a phone on the web shows `earmark://connect?server=…&pair=…`. The iPhone's camera opens it as a deep link, or the app's scanner (`tauri-plugin-barcode-scanner`, `NSCameraUsageDescription`) reads it. `pair` trades the code at once (`{grant: "pair"}`, docs/auth.md "Pairing with a QR code").
- **Browser.** `browser` makes a PKCE verifier and a `state`, and opens `/api/auth/mobile/start` in the default browser (`tauri-plugin-opener`; Safari or Chrome, both checked on the iPhone). The sign-in page comes back with `earmark://auth?code=…&state=…`, and `finish` checks the `state` against the one it started and trades the code with the verifier. The browser, not `ASWebAuthenticationSession`, which no Tauri plugin wraps yet. Its tab stays open afterwards. A Swift plugin can replace it later without changing the server.
- **Deep links.** `tauri-plugin-deep-link` registers the `earmark` scheme (`CFBundleURLTypes`, written into `gen/apple` by its build script). The page handles both links: `getCurrent` at launch, `onOpenUrl` after. `getCurrent` gives the most recent link, not only the launch one, again after every page reload (Connect, a sign-out). So each handled link, from either, is remembered in session storage (`handled`/`isNewLink` in `pairing.ts`), and `getCurrent`'s is skipped when it is that one. A link that fails while connected shows as a banner over the library.
- **The server's address** is only `scheme://host[:port]` (`server_url` in Rust, `serverHost` in `pairing.ts`). A user name or password (`https://earmark.example.com@evil.net`), a path, a query or a fragment is refused, and the host is shown in its punycode form, so one address can't pass for another. The confirm screen shows the host on its own line; the user is secondary.
- **The browser's `state`** is compared in constant time before the waiting sign-in is taken, so a stray `earmark://auth` doesn't cancel the real one.
- **Confirm.** Either way, the tokens wait in Rust's memory while the page asks "Connect to <server> as <user>?". The user comes from `GET /api/auth` with the new token: the code is spent at once, and no lookup endpoint tells a username to whoever holds a code. **Connect** (`keep`) saves them to the Keychain, signs the device the app was connected as before out, and reloads. **Cancel** (`discard`) signs that device out again, as does a new sign-in replacing one still waiting. A plain `http://` address that isn't loopback, a private range or `.local` gets a warning on this screen and under the address field (`inTheClear`, `packages/screens/src/pairing.ts`).
- **Keychain.** The spike's `server.json` (an API key in the clear) is deleted at start. One generic password (`app.earmark.mobile` / `server`): the URL and both tokens as JSON, through `security-framework` (already in the tree with `native-tls`). It is readable after the first unlock, this device only, so a refresh while the phone is locked and playing can still save. It outlives deleting the app, so a fresh install (a TestFlight build over a sideloaded one) starts already paired. iOS asks for local-network access again then, and the first request to a server on the home network fails while it asks (#133). The library tries again on its own, with backoff, when the app comes back to the front and when the network comes back (`packages/screens/src/library.tsx`).
- **Refresh, in the proxy.** It refreshes an access token within a minute of expiry (or half its life, when that is shorter: a 1-minute `MOBILE_ACCESS_MINUTES` token refreshes every 30 s), or one the server answers `401`, then sends the request again. One refresh runs at a time (an async mutex). A request that waited for it uses the new tokens without refreshing again. The new tokens are written only if the app is still connected as before (`swap`): a refresh that ends after a new sign-in doesn't write the old server back. If the refresh's answer is lost (no connection), it tries once more with the same refresh token, which the server allows for 30 seconds. A refused refresh forgets the server, and the page gets `401 signed_out`, which takes it back to the first run. `503 oidc_busy` at sign-in shows the server's "try again in a minute".
- **Device name.** "iPhone" for every phone: iOS gives apps the real name only with an entitlement.

## Settings (#106)

The app shows the shared settings screens (`packages/screens/src/settings.tsx`), given `app` (`{server, onWeb}`): Appearance; Account; and Server for admins (Users, and Library with the review queue and Sync again). Downloads and storage come with offline.

- **Sign out** is the only way to disconnect: `POST /api/auth/sign-out` with the device's token deletes the device on the server, then `disconnect` clears the Keychain and the app is back at the first run. Revoking "This device" in Devices does the same: the next request is `401 signed_out`.
- **This device:** `GET /api/me/devices` marks the caller's own device `current` when it asks with its access token.
- **On the web:** what a device token may not do (`403 session_required`: Connect a phone, API keys, connecting the sign-in provider) and the audit log show "Open on the web" instead (`OnTheWeb`, `packages/screens/src/section.tsx`). The `web` command opens that path on the connected server in the browser.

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

## TestFlight

Each release (`vX.Y.Z`) builds the app on a macOS runner and uploads it to TestFlight (`.github/workflows/testflight.yml`, called from `release.yml` next to the image). The App Store Connect record is "Earmark Read" (the name "Earmark" was taken); the bundle ID is `app.earmark.mobile` and the home-screen name stays "Earmark".

**One-time setup (Apple).**
- App ID `app.earmark.mobile` registered for the team, and the "Earmark Read" app record using it.
- An App Store Connect API key with the **Admin** role (App Store Connect › Users and Access › Integrations › Team Keys). Admin is what lets `xcodebuild -allowProvisioningUpdates` create the cloud-managed distribution certificate and the App Store profile, so no `.p12` or profile is kept anywhere. The `.p8` downloads once.

**Secrets and variable** (repo settings, or `gh`):

```sh
gh secret set APP_STORE_CONNECT_API_KEY_P8 < AuthKey_<KEYID>.p8    # the .p8 file
gh secret set APP_STORE_CONNECT_KEY_ID --body <KEYID>
gh secret set APP_STORE_CONNECT_ISSUER_ID --body <issuer id>       # top of the Team Keys page
gh variable set APPLE_DEVELOPMENT_TEAM --body <team id>
```

**What a run does.** Writes the key to `~/.appstoreconnect/private_keys/AuthKey_<KEYID>.p8`, then `tauri ios build --export-method app-store-connect` with `APPLE_API_KEY`/`APPLE_API_ISSUER`/`APPLE_API_KEY_PATH` (Tauri passes them to `xcodebuild` with `-allowProvisioningUpdates`) and `APPLE_DEVELOPMENT_TEAM`, then `xcrun altool --upload-app` with the same key. The version is set at build time with `--config`: `CFBundleShortVersionString` is the release's version, `CFBundleVersion` the UTC date and time (`YYYYMMDD.HHMMSS`), which only grows. `tauri.conf.json` and `package.json` stay at `0.0.0`; the app isn't a monochange package. `Info.ios.plist` sets `ITSAppUsesNonExemptEncryption` to false (only the system's HTTPS), so a build doesn't wait on the export-compliance question.

**By hand.** Actions › TestFlight › Run workflow, pick a branch and type a version (`gh workflow run testflight.yml --ref <branch> -f version=X.Y.Z`). Also the way to retry a release whose upload failed: rerunning the release workflow doesn't build the app again once the image is published.

**Testers.** After upload, App Store Connect processes the build (minutes to an hour). Internal testers (people on the team in App Store Connect, up to 100) get it at once: TestFlight › Internal Testing › add a group and its testers, with automatic distribution on. External testers need a group under External Testing, and the first build of each version goes through Beta App Review. Testers install the TestFlight app and accept the email invite.

CI: the gated `mobile` job (changes under `apps/mobile`) runs biome, `tsc` and `bun run fmt:rust`, which now also checks the app's Rust, locally too. It also runs `bun run clippy:mobile` and `bun run test:mobile` (both in `bun run check` too) on Linux, against the desktop web view (webkit2gtk). The Keychain is Apple-only, behind `cfg(target_vendor = "apple")`, and off Apple nothing is kept between launches. A change to a package the app uses runs the `js` job, whose biome and typecheck cover the app. No iOS build runs in CI.
