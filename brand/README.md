# Pyxis brand files

The last picture of the boot animation, at rest: the three shapes over PYXIS.
Approved 2026-12-22. How to use it:
[the identity guide, section 14](../docs/identity/pyxis-identity.md#14-the-logo).

| File | For |
|---|---|
| `pyxis-on-dark.svg`, `pyxis-on-light.svg` | the shapes with the name |
| `pyxis-one-colour.svg` | the same in one colour, taken from the text around it |
| `pyxis-symbol.svg`, `pyxis-symbol-one-colour.svg` | the shapes alone |
| `pyxis-wordmark.svg` | the name alone |
| `pyxis-icon.svg`, `pyxis-icon-*.png`, `pyxis.ico`, `pyxis.icns` | the square icon |
| `pyxis-share-card.png` | the picture shown when a page is shared |
| `wallpapers/*.jpg` | still wallpapers, 2560x1600, for places that can't run the live one |
| `templates/page.html` | a page for the docs or the site: type, colours, light and dark, share card |

`python3 brand/render.py` draws all but the wallpapers.
Copies live in `docs/pyxis-icon.svg` and, in pyxis-experience,
`public/pyxis-icon.svg` and `packages/app-sdk/src/brand/`: copy them again
after a change. The letters are Lato Light
(SIL OFL 1.1) as outlines, so the files need no font.

The wallpapers are one moment of the live wallpaper's own scene. From
pyxis-experience, `node scripts/still-wallpapers.mjs OUTDIR` writes them as
PNG; these are saved as JPEG at quality 92.
