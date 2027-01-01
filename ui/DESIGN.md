# Web UI: how it looks and how to change it

For people and agents who change `ui/`. What a page shows is decided in `products/cli-ux/`; this is about how.

## Parts

- Components are shadcn/ui on Base UI, copied into `src/components/ui/`. They are ours: change them there.
- Add one with `npx shadcn@4.24.1 add <name>` in `ui/`, read what it wrote, and delete what nobody uses.
- Composition follows Base UI: `render={<Button />}`, not `asChild`.
- Before writing something new, look for it: `DataTable` (sortable, opens a row), `Segmented` (one of a few views), `StatusBadge` / `StatusDot`, `VerdictBadge` / `CountsBar`, `VerdictIcon` (the same in a list), `StageBar`, `Meter`, `Facts` (a few numbers above a page), `Reader` with `Toc` (long texts), `SearchHits`, `Loading`, `CopyCommand`, `MarkdownWithMermaid`.
- Plain `<select>` needs go to `NativeSelect`: one value of a list needs no more.
- Layout classes that are not components (`.page`, `.card`, `.empty`, `.error-box`, …) are in `@layer components` of `src/index.css`. CSS outside of a layer beats every utility; do not add any.

## Colour

Use the tokens, never a raw colour. Each has a light and a dark value; do not write `dark:` in a page.

| Token | For |
|---|---|
| `background`, `card`, `popover`, `sidebar` | surfaces, from back to front |
| `foreground`, `muted-foreground` | text, and what explains it. There is no third grey |
| `primary` | links, the one main action of a view, what is under way |
| `success` | holds, passed, done |
| `warning` | needs a look: unproven, paused, environment, out of date |
| `destructive` | violated, failed, refused |
| `success-fill`, `warning-fill` | bars only; too light for text |
| `violet` | a kind that is no state (ideas, keywords in code) |

Colour never says something alone: a word or an icon says it, too. A page that is fine is mostly grey, so that what is wrong stands out.
`npm run lint` checks that each text colour has 4.5:1 on each surface, in both themes.

## Type and density

- Five sizes: `text-xs` 12, `text-sm` 13, `text-base` 14, `text-lg` 17, `text-xl` 22. No `text-[…px]`.
- One `text-xl` per page: its title. Sections use `.section-title` or `text-base font-semibold`.
- Numbers that are compared get `tabular-nums`. Ids, commits, paths and commands are `font-mono`.
- No all-caps labels and no extra letter spacing: most of the text is Chinese.
- Lists are 36–40 px per row. Running text is at most 78 characters wide (`.prose`).

## Pages

- **List and detail.** Things people compare are a table. Opening one shows it beside the list, or in a `Sheet`, and the list stays where it was. The open one and the filters are in the URL.
- **Say it once.** What is true of the whole page ("not the current commit") stands at the top, not on each row.
- **Problems first.** Sort what needs somebody above what is fine.
- **Empty, loading, failed** are three different things: `.empty` with what to do next, `Loading` in the shape of the list, `.error-box` with what the engine said.
- A list that is cut says how many more there are.

## Words

- Every string is bilingual: `t("中文", "English")`. Times through `formatTime`, reasons through `reasonText`.
- A button says what it does ("暂停接单"), not "确定".

## Before handing in

1. `npm run lint && npm run build`
2. Look at the page in light and dark, at 1440 and 390 px wide, with the keyboard only.
3. Check the changed files against `.devin/skills/web-design-guidelines`.
