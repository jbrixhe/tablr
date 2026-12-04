import type { CSSProperties } from "react";

/** A Restaurant's look: the handful of values set during Restaurant setup. */
export type RestaurantTheme = {
  /** Main colour: buttons, selected choices, focus rings. Any CSS colour. */
  brand: string;
  /** Text on the brand colour; must contrast with it. */
  brandForeground: string;
  /** Corner radius, e.g. "0.5rem"; "0" for square corners. */
  radius?: string;
  /** Font stack; defaults to the system font, so the widget fits the site. */
  font?: string;
};

/**
 * CSS variables for an element's `style`. Sets the derived variables too,
 * because a variable that refers to another (`--primary: var(--brand)`) is
 * resolved where it is declared, not where `--brand` is overridden.
 */
export function restaurantTheme(theme: RestaurantTheme): CSSProperties {
  const vars: Record<string, string> = {
    "--brand": theme.brand,
    "--brand-foreground": theme.brandForeground,
    "--primary": theme.brand,
    "--primary-foreground": theme.brandForeground,
    "--ring": theme.brand,
    "--sidebar-primary": theme.brand,
    "--sidebar-primary-foreground": theme.brandForeground,
  };
  if (theme.radius !== undefined) vars["--radius"] = theme.radius;
  if (theme.font !== undefined) vars["--font"] = theme.font;
  return vars as CSSProperties;
}
