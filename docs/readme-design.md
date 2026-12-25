# README design

One look for the front pages of our repositories, after the README of [Soulshale](https://github.com/hthoene/soulshale). It is for people who do not know the plugin: they should see within a few seconds what it is, whether it runs on their server and how to get it.

## Order

1. **Head**, centred: logo (112 wide), name, one bold line, one sentence, two rows of badges, links to the sections.
2. **Notice:** how far the plugin is, as `> [!WARNING]`. Its wording is decided for each plugin and is not changed along the way.
   Below it, as a quotation of its own: "**Built with AI.** …", with the wording of the other READMEs.
3. **What it does:** two sentences, one example with a command and the answer, then five to seven points, the strongest first. What is missing or surprises goes into the table "Good to know".
4. **Install**, **First steps**, and **Speed** if there are measurements.
5. **Documentation** as a table, **More for your server** with our other public plugins, **Help**, a few lines for developers, **Licence**.

A library shows a whole example right after the notice. Where nothing can be installed yet, the notice says so, and Install and First steps are left out.

## Badges

| Row | Badges |
|---|---|
| 1 | release, oldest Soulshale, Minecraft, licence; Rust for a library; CI only if the repository has a workflow |
| 2 | website, documentation in the repository, Discord |

Gold is `e2ac3f`, as in Soulshale's README. In a private repository badges cannot ask GitHub: only those with a fixed text, and none for a release that does not exist.

## Logo

- `docs/assets/logo.svg`, square, `viewBox="0 0 200 200"`, below 2 KB, drawn by us.
- Solid bodies seen from above at an angle, as in Soulshale's logo: top `#e3b85c`, left `#c08a2e`, right `#8f6018`. No outlines, no text, no other colours.
- One simple sign for what the plugin does, recognisable at 32 pixels and different from the others. Gaps are cut out and not painted, so that it fits light and dark pages.
- Nothing that recalls the logo of the original, and no graphics of Minecraft.

## Plugin list on soulshale.org

As soon as the repository of a plugin is public:

- GitHub: a description in one line and the topic `soulshale-plugin`; without the topic the list does not find it. A library does not get the topic.
- `soulshale-plugin.toml` in the main folder: name, description, category, where to report problems, image. [All fields](https://soulshale.org/plugin-info).
- `docs/assets/icon.png`: the logo, 400 pixels wide, in the middle of a tile of 512 × 512 in `#1e1e1e`. The list takes no SVG.

## Text

- Short sentences and simple words. Tables instead of long lists. Details belong into `docs/`.
- Only what is on `main`. If the released version lacks something, say so.
- Numbers only with a source in our documents; date, version and machine stand below in one `<sub>` line.
- No promises, no invented pictures, no command named after the original.

Look at it on GitHub before it is done: light and dark, wide and on a phone, and click every link.
