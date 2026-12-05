import { describe, expect, it, vi } from "vitest";
import {
  apiLinks,
  fetchSchema,
  jsonForScript,
  schemaUrl,
  widgetAttributes,
} from "./index";

describe("<TablrBooking> helpers", () => {
  it("asks Tablr for the schema.org data in the page's language", () => {
    expect(
      schemaUrl({
        server: "https://book.test/",
        restaurant: "r-1",
        lang: "nl",
      }),
    ).toBe("https://book.test/api/public/restaurants/r-1/schema.org?lang=nl");
  });

  it("fails the build rather than publish without the data", async () => {
    const down = vi.fn(async () => new Response("", { status: 503 }));
    await expect(
      fetchSchema({ server: "https://book.test", restaurant: "r-1" }, down),
    ).rejects.toThrow("answered 503");
  });

  it("keeps the data from closing its script element", () => {
    const json = jsonForScript({ name: "</script><script>alert(1)</script>" });
    expect(json).not.toContain("</script>");
    expect(JSON.parse(json).name).toBe("</script><script>alert(1)</script>");
  });

  it("passes only the attributes given", () => {
    expect(
      widgetAttributes({
        server: "https://book.test/",
        restaurant: "r-1",
        brand: "#7a1f2b",
      }),
    ).toEqual({
      server: "https://book.test",
      restaurant: "r-1",
      brand: "#7a1f2b",
    });
  });
});

describe("<TablrHead>", () => {
  it("points AI Assistants at the public API and its guide", () => {
    expect(apiLinks("https://book.test/")).toEqual([
      {
        rel: "service-desc",
        href: "https://book.test/api/public/openapi.json",
        type: "application/openapi+json",
      },
      {
        rel: "service-doc",
        href: "https://book.test/llms.txt",
        type: "text/markdown",
      },
    ]);
  });
});
