import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { Button } from "../components/button";
import { restaurantTheme } from "./theme";

describe("restaurantTheme", () => {
  it("sets the brand and every variable derived from it", () => {
    expect(
      restaurantTheme({ brand: "#7a1f2b", brandForeground: "#ffffff" }),
    ).toEqual({
      "--brand": "#7a1f2b",
      "--brand-foreground": "#ffffff",
      "--primary": "#7a1f2b",
      "--primary-foreground": "#ffffff",
      "--ring": "#7a1f2b",
      "--sidebar-primary": "#7a1f2b",
      "--sidebar-primary-foreground": "#ffffff",
    });
  });

  it("sets radius and font only when given", () => {
    const vars = restaurantTheme({
      brand: "green",
      brandForeground: "white",
      radius: "0",
      font: "Georgia, serif",
    });
    expect(vars).toMatchObject({ "--radius": "0", "--font": "Georgia, serif" });
  });

  it("applies to any element, so a themed Button picks it up", () => {
    render(
      <div
        data-testid="restaurant"
        style={restaurantTheme({ brand: "#7a1f2b", brandForeground: "#fff" })}
      >
        <Button>Réserver</Button>
      </div>,
    );
    expect(
      screen.getByTestId("restaurant").style.getPropertyValue("--primary"),
    ).toBe("#7a1f2b");
    expect(screen.getByRole("button", { name: "Réserver" })).toHaveAttribute(
      "data-slot",
      "button",
    );
  });
});
