---

title: Install
description: Run Earmark with Docker Compose.
---

Earmark is one Docker image holding the server and the web app. It reads your books from a folder, so the only things it needs are that folder and a place to keep its database.

## With Docker Compose

1. In a folder for Earmark, download the latest release's [`compose.yaml`](https://github.com/alexwine36/earmark/blob/main/compose.yaml), which pins its image, and its settings, [`.env.example`](https://github.com/alexwine36/earmark/blob/main/.env.example), as `.env`:

   ```sh
   tag=$(basename "$(curl -fsSLo /dev/null -w '%{url_effective}' https://github.com/alexwine36/earmark/releases/latest)")
   curl -fsSLO "https://raw.githubusercontent.com/alexwine36/earmark/$tag/compose.yaml"
   curl -fsSL -o .env "https://raw.githubusercontent.com/alexwine36/earmark/$tag/.env.example"
   ```

2. In `compose.yaml`, point the books volume at the folder holding your ebooks and audiobooks. It's mounted read-only at `/media/books`; keep that path, since books are known by their paths.
3. Make the data folder, owned by the user the image runs as (uid 1000), or set `user:` in `compose.yaml`:

   ```sh
   mkdir -p data && sudo chown 1000:1000 data
   docker compose up -d
   docker compose logs -f
   ```

4. Open `http://<server>:8080`. Until there's an admin, Earmark is _in setup_: the log shows a setup code, and [Sign-in](../sign-in/) has the two ways to make the first admin.

If 8080 is taken on the host, change the host side of `ports` in `compose.yaml`, such as `"8081:8080"`, and open that port instead.

The first book to be processed downloads the speech model (`MODEL`; `base.en` is about 150 MB) into `data/hf`; later starts reuse it. New books show up at the next scan, every 5 minutes by default ([`SCAN_INTERVAL_SECS`](../configuration/#scan_interval_secs)).

## Image tags

GitHub publishes the image to `ghcr.io/alexwine36/earmark`, built for x86-64 CPUs with AVX2.

| Tag      | What it is                                                      |
| -------- | --------------------------------------------------------------- |
| `X.Y.Z`  | exactly that release, such as `0.6.0`: what `compose.yaml` pins |
| `X.Y`    | the latest X.Y.x release, such as `0.6`: fixes only             |
| `latest` | the latest release, including the next minor version's changes  |
| `main`   | every merge to `main`: the bleeding edge, untested by a release |

## Building the image yourself

Build your own image for AVX-512 or a GPU. From a copy of the repository:

```sh
docker build --build-arg AVX512=ON -t earmark:latest .
```

- `AVX512=ON` adds AVX-512 kernels, for CPUs that have them (AMD Zen 4 and 5, recent Intel). Without it the image needs only AVX2.
- `GPU=vulkan` builds whisper.cpp with Vulkan and Mesa RADV, for an AMD GPU. Tag it `earmark:vulkan`, then in `compose.yaml` use that image and uncomment `devices` and `group_add`.

On a Mac, build for the server's platform and copy the image over SSH:

```sh
docker buildx build --platform linux/amd64 --build-arg AVX512=ON -t earmark:latest --load .
docker save earmark:latest | gzip | ssh server 'gunzip | docker load'
```

When a model loads, the log lists whisper.cpp's CPU features (`AVX2 = 1`, and `AVX512 = 1` with `AVX512=ON`).

## Next

- [Your library](../library/): how to lay out the books folder, and how Earmark pairs ebooks with audiobooks.
- [Sign-in](../sign-in/): the first admin, a reverse proxy, and a sign-in provider.
- [Configuration](../configuration/): every setting.
