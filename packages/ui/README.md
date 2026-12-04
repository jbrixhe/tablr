# @tablr/ui

Shared React components for the staff app and the Booking Widget: [shadcn/ui](https://ui.shadcn.com) on Base UI primitives, styled with Tailwind v4.

## Adding a component

```sh
cd packages/ui
pnpm dlx shadcn@latest add calendar   # lands in src/components/
```

Apps import components as `@tablr/ui/components/calendar` and the stylesheet as `@tablr/ui/globals.css`. The Booking Widget uses no pop-ups (they would render outside its Shadow DOM): prefer inline components.

## A Restaurant's look

Four tokens: `brand`, `brandForeground`, `radius` and `font`. Apply them to any element:

```tsx
<div style={restaurantTheme({ brand: "#7a1f2b", brandForeground: "#fff" })}>
  …
</div>
```

The tokens are declared on `:root` and `:host`, so they also apply inside the widget's Shadow DOM. Without a `font`, the system font is used, so the widget fits each Restaurant's site.
