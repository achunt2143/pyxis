// Build a portable study using the same staged libraries as the Alpha 8 apps.
import { readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
const here = fileURLToPath(new URL('.', import.meta.url))
const experience = resolve(here, '../../../../../pyxis-experience')
const require = createRequire(resolve(experience, 'package.json'))
const { build } = require('esbuild')
const { outputFiles } = await build({
  absWorkingDir: here, entryPoints: ['study.jsx'], bundle: true, write: false,
  minify: true, jsx: 'automatic', define: { 'process.env.NODE_ENV': '"production"' },
  alias: { sdk: resolve(experience,'packages/app-sdk/src') },
  nodePaths: [resolve(experience,'node_modules')], mainFields: ['module','main'],
})
const read = file => readFileSync(file,'utf8')
const data = file => readFileSync(file).toString('base64')
const lib = resolve(experience,'node_modules/remochi/dist')
const fonts = {}
const kit = read(resolve(lib,'index.esm.css')).replace(/url\((fonts\/[\w-]+\.woff)\)/g, (_, font) => {
  // The family aliases share five actual font files.
  fonts[font] ??= data(resolve(lib,font))
  return 'url(data:font/woff;base64,'+fonts[font]+')'
})
const current = {}
for (const [app, port] of Object.entries({Notes:5183,Contacts:5184,Tasks:5185})) {
  current[app] = {}
  for (const theme of ['light','dark']) {
    current[app][theme] = 'data:image/png;base64,'+data(resolve(here,'../build/feel/'+port+'-'+theme+'.png'))
  }
}
const markup = `<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Mochi in Pyxis · Alpha 8</title>
<!-- ${read(resolve(lib,'fonts/OFL.txt')).replaceAll('--','- -')} -->
<style>${kit}\n${read(resolve(experience,'packages/app-sdk/src/identity.css'))}\n${read(resolve(here,'study.css'))}</style>
<div id="root"></div>
<script>window.currentScreens=${JSON.stringify(current)};</script>
<script>${outputFiles[0].text.replaceAll('</script','<\\/script')}</script></html>`
writeFileSync(process.argv[2] || resolve(here,'index.html'), markup)
