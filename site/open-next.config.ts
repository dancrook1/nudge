import { defineCloudflareConfig } from "@opennextjs/cloudflare";
import staticAssetsIncrementalCache from "@opennextjs/cloudflare/overrides/incremental-cache/static-assets-incremental-cache";

// The site is fully prerendered, so pages are served from Workers static assets.
// Swap to the R2 cache if a page ever needs revalidation or "use cache".
export default defineCloudflareConfig({
  incrementalCache: staticAssetsIncrementalCache,
});
