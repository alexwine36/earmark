---

title: Upgrade
description: Move to a new release, and what to change when you do.
---

Each release moves `compose.yaml`'s image pin to the new version. To upgrade, set the new version in your `compose.yaml` (or copy the file again), then:

```sh
docker compose pull
docker compose up -d
```

Read [What's new](../releases/) first: a release that needs something from you starts with an upgrade note.

## Pinning

`compose.yaml` pins an exact version, such as `ghcr.io/alexwine36/earmark:0.6.0`. Pin `0.6` instead to get fixes but not new features, or `latest` to follow every release. Earmark is before 1.0: a minor version (0.6 → 0.7) can change things you rely on, and its notes say how.

## From a version without accounts (before 0.3.0)

The server now needs an admin before it shows anything. After the upgrade, set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE`, or use the setup code from `docker compose logs earmark` ([Sign-in](../sign-in/)). Every saved position becomes the first admin's, and the first device that loads Earmark after the upgrade keeps its settings, which become theirs.

## Behind a reverse proxy (0.4.0 and later)

Set [`TRUSTED_PROXIES`](../configuration/#trusted_proxies) to the proxy's network subnet, or every client shares the proxy's address and its sign-in limits. The server logs a warning when it's missing.
