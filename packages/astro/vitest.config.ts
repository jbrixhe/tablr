import { getViteConfig } from "astro/config";

// Astro's own Vite setup, so tests can render .astro components.
export default getViteConfig({ test: {} });
