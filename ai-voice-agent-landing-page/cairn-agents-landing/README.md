# Vestigium landing — adapted from a 21st template

This is the runnable Vite + React + TypeScript host for the Vestigium landing page, adapted from the 21st template **AI Voice Agent Landing Page** by Kedhareswer Naidu (MIT, https://21st.dev/@kedhareswer/templates/ai-voice-agent-landing-page).

## Run locally

```bash
cd ai-voice-agent-landing-page/cairn-agents-landing
npm install
npm run dev
# open http://localhost:5173/
```

The dev server is configured on port 5173 (`vite --host 0.0.0.0 --port 5173`).

## What was adapted for Vestigium

- Brand and mark: `Vestigium` with the three-line orange tile mark in `src/components/ui/cairn-agents-landing.tsx`.
- Hero copy, announcement, navigation and three rotating evidence scenarios (missing rsync, PATH mask, silent output drift).
- Palette: cream `#f7f7f4`, ink `#0c0d0d`, orange `#f54e00`, green `#176a4d`, with drawn ridge fallbacks instead of remote photos.
- Template sections not relevant to Vestigium are hidden (`canvas`, `call`, `quotes`, `logos`, `cta`, default footer); the template's hero, chat sequence and stats remain.
- Vestigium-specific sections in `src/App.tsx` + `src/styles.css`: four failure modes, verification ledger, empty-output rejection, minimal patch, honest status, free CLI/pilot offer and footer.
- No external images or runtime network requests. Inter/JetBrains Mono use the local/system fallback stack.
- Footer credits the original template author and license.

## Commands

```bash
npm run dev        # dev server on http://localhost:5173
npm run build     # tsc --noEmit && vite build
npm run preview   # preview build on http://localhost:4173
npm run typecheck # tsc --noEmit
```

## Template source

- Original template component: `components/cairn-agents-landing/cairn-agents-landing.tsx` (unchanged copy downloaded by `21st template add`)
- Adapted component: `src/components/ui/cairn-agents-landing.tsx`
