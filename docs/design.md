# Vestigium landing-page design system

Reference implementation: `docs/index.html`. This design language was supplied by Roshan as `design.md` and adapts an editorial, warm-neutral developer-tool aesthetic.

## Principles

- Warm cream canvas, never pure white as the page floor.
- Warm near-black ink for display and body.
- One brand voltage: orange, reserved for primary CTAs and the wordmark/accent; used scarcely.
- Display typography stays at weight 400 with negative letter-spacing; "magazine voice", never bold.
- JetBrains Mono on every code surface. Code surfaces are a major part of the page.
- Hairline-only depth: no drop shadows, no elevation tiers.
- 80px section rhythm on desktop; 4px base spacing unit.
- Pastel timeline pills are scoped to an in-product timeline visualization only, never used as system action/status colors.

## Color tokens

| Token | Value | Use |
| --- | --- | --- |
| `--primary` | `#f54e00` | Primary CTA, wordmark accent |
| `--primary-active` | `#d04200` | Press state |
| `--canvas` | `#f7f7f4` | Page floor |
| `--canvas-soft` | `#fafaf7` | IDE/mockup panes |
| `--surface-card` | `#ffffff` | Cards and code blocks |
| `--surface-strong` | `#e6e5e0` | Badges, tag pills |
| `--hairline` | `#e6e5e0` | 1px dividers and card outlines |
| `--hairline-soft` | `#efeee8` | Lighter dividers |
| `--hairline-strong` | `#cfcdc4` | Stronger panel outline |
| `--ink` | `#26251e` | Display, body emphasis |
| `--body` | `#5a5852` | Running text |
| `--muted` | `#736f65` | Subtitles/captions (accessibility-adjusted from the reference muted so small text reaches 4.5:1 on canvas) |
| `--on-primary` | `#1a1915` | Dark warm text on orange so the 14px CTA label reaches 5.0:1 contrast (white on `#f54e00` is 3.52:1) |
| `--timeline-thinking` | `#dfa88f` | Peach pill — capture/timeline only |
| `--timeline-grep` | `#9fc9a2` | Mint pill — capture/timeline only |
| `--timeline-read` | `#9fbbe0` | Blue pill — compare/timeline only |
| `--timeline-edit` | `#c0a8dd` | Lavender pill — propose/timeline only |
| `--timeline-done` | `#c08532` | Gold pill — verify/timeline only |
| `--semantic-success` | `#1f8a65` | Confirmation borders/indicators |
| `--semantic-error` | `#cf2d56` | Validation errors |

## Typography

Single sans family: `Inter, system-ui, "Helvetica Neue", Helvetica, Arial, sans-serif` (Inter is the open-source substitute for the licensed CursorGothic). Code: `"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`.

| Role | Size | Weight | Line height | Tracking |
| --- | --- | --- | --- | --- |
| display-mega (h1) | 72px desktop / 56 tablet / 32 mobile | 400 | 1.1 | -2.16px |
| display-lg (section h2) | 36px | 400 | 1.2 | -0.72px |
| display-md | 26px | 400 | 1.25 | -0.325px |
| display-sm | 22px | 400 | 1.3 | -0.11px |
| title-md | 18px | 600 | 1.4 | 0 |
| title-sm | 16px | 600 | 1.4 | 0 |
| body-md | 16px | 400 | 1.5 | 0 |
| body-sm | 14px | 400 | 1.5 | 0 |
| caption | 13px | 400 | 1.4 | 0 |
| caption-uppercase | 11px | 600 | 1.4 | 0.88px |
| code | 13px | 400 | 1.5 | 0 |
| button | 14px | 500 | 1.0 | 0 |
| nav-link | 14px | 500 | 1.4 | 0 |

## Layout and shapes

- Max content width: 1200px. 12-column editorial grid; 2-up split features, 3-up benefits, 5-column footer.
- Section padding: 80px desktop, 48px mobile.
- Spacing: 4, 8, 12, 16, 20, 24, 32, 48, 80px.
- Radius: 4px inline tags, 6px compact rows, 8px CTA buttons/form inputs, 12px cards/IDE panes, 9999px pills/badges.
- No shadows. Depth comes from white cards on cream, 1px hairlines and ink-on-cream contrast.
- Responsive: <640 mobile (32px h1, 1-up grid, compact nav), 640–1024 tablet (56px h1, 2-up), 1024–1280 desktop (72px h1, 3-up), >1280 capped at 1200px.

## Components used on `docs/index.html`

- **top-nav** — 64px tall, cream, wordmark left, horizontal links, GitHub + primary CTA right, CSS-only mobile menu below 768px.
- **button-primary** — orange `#f54e00`, dark warm text, 14/500, 8px radius, 40px min-height (44px on touch/mobile).
- **button-primary-active** — `#d04200`.
- **button-secondary** — white surface, ink text, 1px `--hairline-strong`.
- **button-download** — ink background, canvas text, 44px height.
- **button-tertiary-text** — inline ink link.
- **hero-band** — centered 72px/400 headline, subhead, ink CTA + tertiary link, then a centered white IDE-mockup card.
- **ide-mockup-card** — white card, 1px hairline, 12px radius, no outer padding; internal panes fill the edges.
- **timeline pane** — `canvas-soft` pane with 5 pastel stage pills (Capture source, Capture target, Compare, Propose, Verify), used only as the product workflow visualization.
- **code-block** — white surface, ink text, JetBrains Mono 13px, 12px radius, 20px padding, 1px hairline; light syntax colors.
- **feature-card** — white, 1px hairline, 12px radius, 24px padding, 18px/600 title.
- **comparison-card** — white 2-column split for ledger vs rejection evidence.
- **badge-pill** — uppercase 11/600 pill on `--surface-strong` with ink text.
- **pricing-tier-card / pricing-tier-featured** — white free-CLI card and inverted-ink pilot card.
- **cta-band** — centered display-lg heading + single orange CTA, 96px vertical padding.
- **footer** — 5-column link list on canvas, 64×48px padding.

## Accessibility adjustments

- Primary button text uses `#1a1915` instead of white (5.0:1 vs 3.52:1 at 14px).
- Muted body/caption text uses `#736f65` (4.67:1 on canvas) instead of `#807d72` (3.84:1).
- Status is always expressed with text (`PASS`, `FAIL`, `NO`, `NOT PERFORMED`), never color alone.
- Keyboard-visible focus outlines use a 3px high-contrast warm orange ring.
- `prefers-reduced-motion` is respected; there are no auto-playing animations.
- All interactive targets are at least 24×24px on desktop; primary buttons are ≥40px and mobile buttons ≥44px.
- No scripts, external fonts, images or network requests are loaded by the landing page.
