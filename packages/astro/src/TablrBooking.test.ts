import { experimental_AstroContainer as AstroContainer } from "astro/container";
import { afterEach, expect, it, vi } from "vitest";
import TablrBooking from "./TablrBooking.astro";

afterEach(() => vi.unstubAllGlobals());

it("renders the schema.org data and the widget", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      expect(url).toBe(
        "https://book.test/api/public/restaurants/r-1/schema.org?lang=fr",
      );
      return Response.json({ "@type": "Restaurant", name: "Chez Marie" });
    }),
  );
  const container = await AstroContainer.create();
  const html = await container.renderToString(TablrBooking, {
    props: {
      server: "https://book.test",
      restaurant: "r-1",
      lang: "fr",
      brand: "#7a1f2b",
    },
  });
  expect(html).toContain(
    '<script type="application/ld+json">{"@type":"Restaurant","name":"Chez Marie"}</script>',
  );
  expect(html).toContain('src="https://book.test/widget/tablr-booking.js"');
  expect(html).toMatch(
    /<tablr-booking[^>]*restaurant="r-1"[^>]*brand="#7a1f2b"/,
  );
});
