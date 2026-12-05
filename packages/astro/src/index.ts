/** Helpers behind <TablrBooking>, kept apart so they can be tested alone. */

export type TablrBookingProps = {
  /** Tablr's address, e.g. https://book.example.be */
  server: string;
  restaurant: string;
  /** The page's language; also the language of the schema.org data. */
  lang?: string;
  /** The Restaurant's look. */
  brand?: string;
  brandForeground?: string;
  radius?: string;
  font?: string;
};

export function base(server: string): string {
  return server.replace(/\/+$/, "");
}

export function schemaUrl(
  props: Pick<TablrBookingProps, "server" | "restaurant" | "lang">,
): string {
  const url = `${base(props.server)}/api/public/restaurants/${encodeURIComponent(props.restaurant)}/schema.org`;
  return props.lang ? `${url}?lang=${encodeURIComponent(props.lang)}` : url;
}

/**
 * The Restaurant's schema.org data, fetched when the site is built. A failure
 * fails the build: a site with wrong opening hours is worse than the
 * previous build.
 */
export async function fetchSchema(
  props: Pick<TablrBookingProps, "server" | "restaurant" | "lang">,
  fetcher: typeof fetch = fetch,
): Promise<unknown> {
  const url = schemaUrl(props);
  const response = await fetcher(url);
  if (!response.ok) {
    throw new Error(`Tablr: ${url} answered ${response.status}`);
  }
  return response.json();
}

/** JSON for inside a <script> element: `<` is escaped so the data cannot end it. */
export function jsonForScript(data: unknown): string {
  // U+2028 and U+2029 end lines in old JavaScript parsers: escape them too.
  return JSON.stringify(data)
    .replaceAll("<", "\\u003c")
    .replaceAll(String.fromCharCode(0x2028), "\\u2028")
    .replaceAll(String.fromCharCode(0x2029), "\\u2029");
}

/** The <tablr-booking> element's attributes. */
export function widgetAttributes(
  props: TablrBookingProps,
): Record<string, string> {
  const attributes: Record<string, string> = {
    server: base(props.server),
    restaurant: props.restaurant,
  };
  const optional: [string, string | undefined][] = [
    ["lang", props.lang],
    ["brand", props.brand],
    ["brand-foreground", props.brandForeground],
    ["radius", props.radius],
    ["font", props.font],
  ];
  for (const [name, value] of optional) if (value) attributes[name] = value;
  return attributes;
}

/**
 * Links for the page's <head> telling AI Assistants and developers where
 * Tablr's public API is described (RFC 8631): its OpenAPI document, and the
 * guide written for them.
 */
export function apiLinks(
  server: string,
): { rel: string; href: string; type: string }[] {
  return [
    {
      rel: "service-desc",
      href: `${base(server)}/api/public/openapi.json`,
      type: "application/openapi+json",
    },
    {
      rel: "service-doc",
      href: `${base(server)}/llms.txt`,
      type: "text/markdown",
    },
  ];
}
