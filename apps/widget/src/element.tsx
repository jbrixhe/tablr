/**
 * <tablr-booking>: the Booking Widget as a custom element, so any website
 * can embed it with one script tag. It renders inside a Shadow DOM with its
 * own stylesheet: the site's styles don't reach it, and its styles don't leak.
 *
 *   <script type="module" src="https://…/tablr-booking.js"></script>
 *   <tablr-booking restaurant="…" brand="#7a1f2b"></tablr-booking>
 *
 * Attributes: restaurant (required), server (default: where the script came
 * from), lang, date, party, area, manage, and the look: brand,
 * brand-foreground, radius, font.
 */

import { createRoot, type Root } from "react-dom/client";
import css from "./widget.css?inline";
import { BookingWidget } from "./Widget";

const ATTRIBUTES = [
  "restaurant",
  "server",
  "lang",
  "date",
  "party",
  "area",
  "manage",
  "brand",
  "brand-foreground",
  "radius",
  "font",
] as const;

/**
 * Tailwind declares its internal variables with `@property`, which browsers
 * ignore inside a Shadow DOM: they are copied once to the page, where they
 * change nothing but make shadows and rings work in the widget.
 */
function hoistPropertyRules() {
  if (document.getElementById("tablr-booking-properties")) return;
  const rules = css.match(/@property[^{]+\{[^}]*\}/g);
  if (!rules) return;
  const style = document.createElement("style");
  style.id = "tablr-booking-properties";
  style.textContent = rules.join("\n");
  document.head.append(style);
}

const scriptOrigin = new URL(import.meta.url).origin;

export class TablrBooking extends HTMLElement {
  static observedAttributes = ATTRIBUTES;
  private root: Root | null = null;

  connectedCallback() {
    if (!this.root) {
      hoistPropertyRules();
      const shadow = this.shadowRoot ?? this.attachShadow({ mode: "open" });
      const style = document.createElement("style");
      style.textContent = css;
      const mount = document.createElement("div");
      shadow.replaceChildren(style, mount);
      this.root = createRoot(mount);
    }
    this.render();
  }

  disconnectedCallback() {
    this.root?.unmount();
    this.root = null;
  }

  attributeChangedCallback() {
    if (this.root) this.render();
  }

  private render() {
    const restaurant = this.getAttribute("restaurant");
    if (!restaurant) return;
    const a = (name: string) => this.getAttribute(name);
    const party = Number(a("party"));
    this.root!.render(
      <BookingWidget
        // A new Restaurant or link starts afresh.
        key={`${restaurant}|${a("manage")}`}
        server={a("server") ?? scriptOrigin}
        restaurant={restaurant}
        lang={a("lang")}
        date={a("date")}
        party={Number.isInteger(party) && party > 0 ? party : null}
        area={a("area")}
        manage={a("manage")}
        theme={{
          brand: a("brand") ?? undefined,
          brandForeground: a("brand-foreground") ?? undefined,
          radius: a("radius") ?? undefined,
          font: a("font") ?? undefined,
        }}
      />,
    );
  }
}

if (!customElements.get("tablr-booking")) {
  customElements.define("tablr-booking", TablrBooking);
}
