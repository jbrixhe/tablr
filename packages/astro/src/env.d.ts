/// <reference types="astro/client" />

// Plain tsc does not know .astro files (Astro's editor tooling does).
declare module "*.astro" {
  const Component: import("astro/runtime/server/index.js").AstroComponentFactory;
  export default Component;
}
