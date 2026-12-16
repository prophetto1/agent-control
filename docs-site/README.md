# Agent Control developer docs

This Starlight site builds the standalone Agent Control developer documentation from Markdown.

Use Node.js 24 or later and pnpm 11 or later. From the `docs-site` directory, run:

```powershell
pnpm install --frozen-lockfile
pnpm dev
```

For a production-style local preview, run `pnpm build` followed by `pnpm preview`. The build writes static files to `dist/` and creates the Pagefind search index.

Add public pages in `src/content/docs/`. Include a title in the frontmatter. Starlight discovers pages from this folder. Put supporting images in `src/assets/` and link to them from Markdown. Review changes in Git before publishing.
