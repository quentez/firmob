// Before each build: plugins/<id>/image.png becomes assets/devices/<id>.png.
import { accessSync, constants, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from 'node:fs';
const out = 'assets/devices';
const ids = readdirSync('../plugins').filter((id) => existsSync(`../plugins/${id}/image.png`));
mkdirSync(out, { recursive: true });
for (const file of readdirSync(out)) if (!ids.includes(file.replace(/\.png$/, ''))) rmSync(`${out}/${file}`);
for (const id of ids) {
  const from = `../plugins/${id}/image.png`, to = `${out}/${id}.png`;
  if (!existsSync(to) || !readFileSync(to).equals(readFileSync(from))) copyFileSync(from, to);
}
if (!existsSync('flash-bin/firmob-flash') || !existsSync('modules/apple/FirmobCore.xcframework')) {
  console.error('The Rust half is not built: run tools/build-native.sh');
  process.exit(1);
}
accessSync('flash-bin/firmob-flash', constants.X_OK); // The app runs it, so a build without this bit can't update anything.
