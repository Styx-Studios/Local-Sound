# Interface catalogs

Translations of the app's English source text, one directory per locale, in the suite's format
(`craft-i18n`, vendored in `libs/craft-libs/crates/i18n`):

```
locales/<code>/localsound.tsv   # this app's strings
```

Format, one row per line, columns separated by a TAB: `context <TAB> English source text <TAB>
translation`. The header comment of each catalog documents the details (`@id`, `@plural`, `@msg`,
escapes, placeholders, and the rule that a trailing "." must appear in both columns).

**The catalogs hold no translated rows yet.** The workstation's interface is English only in this
version: it comes from the upstream project, which had no catalogs at the revision this app was
ported from. Wiring its text through these catalogs is the first item of the ROADMAP. Until then
nothing reads the catalogs; the rows the template shipped translated a shell this app does not
have, so they were removed rather than left to lie.

- Clean room: write every row from the plain meaning of the English text. Do not copy another
  product's localisation or string table; `assets/ATTRIBUTION.md` records who translated what.
