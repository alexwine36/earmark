set -euo pipefail
(cd apps/site && bun run config-reference >/dev/null)
if ! git --no-pager diff --exit-code apps/site/src/content/docs/docs/configuration.md; then
  echo "The site's configuration page is out of date with .env.example: run 'bun run config-reference' in apps/site and commit."
  exit 1
fi
echo "site OK"
