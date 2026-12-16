// Generates row-values.json: what Obsidian's `stringifyYaml` writes for one
// frontmatter property, the oracle of tests/integration_vault_row_quoting.rs.
//
// Obsidian 1.15.1 (obsidian.asar, app.js) defines
//   function Ca(o){return XF(o,null,{nullStr:"",lineWidth:0,aliasDuplicateObjects:!1})}
// and exports it as `stringifyYaml`; XF is `stringify` from the npm `yaml`
// package. Its bundle has the `stringKeys` option (yaml >= 2.6) but not
// `trailingComma` (yaml >= 2.8), hence yaml@2.7.1 here.
//
// To regenerate (node resolves `yaml` next to the script, so copy it):
//   dir=$(mktemp -d) && cp row-values.mjs "$dir" && cd "$dir" \
//     && pnpm add yaml@2.7.1 && node row-values.mjs > <repo>/tests/fixtures/vault_book/obsidian/row-values.json
import { stringify } from "yaml";
import { createRequire } from "module";
const require = createRequire(import.meta.url);
const version = require("yaml/package.json").version;

function stringifyYaml(o) {
  return stringify(o, null, { nullStr: "", lineWidth: 0, aliasDuplicateObjects: false });
}

// mulberry32: a fixed seed, so the corpus is reproducible.
function rng(seed) {
  return () => {
    seed |= 0;
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const random = rng(20261216);
const pick = (xs) => xs[Math.floor(random() * xs.length)];

const named = [
  "Lu", "À lire", "En cours", "États-Unis", "Été", "📚", "📚 Livres", "naïve café",
  "true", "True", "TRUE", "false", "False", "FALSE", "null", "Null", "NULL", "~", "",
  "yes", "no", "on", "off", "y", "n", "Yes", "NO",
  "12", "-12", "+12", "007", "0o17", "0o8", "0x1F", "0xG", "0b101", "1_000",
  "1.5", ".5", "5.", "-1.5", "1e5", "1E5", "1e+5", "1e-5", "1.5e3", "e5", "1e",
  ".inf", ".Inf", "-.inf", "+.INF", ".nan", ".NaN", "inf", "nan", "NaN", "Infinity",
  "<<", "=", "2026-01-01", "2026-1-1", "2026-12-16T09:30", "2026-12-16T09:30:00+01:00",
  "2026-12-16 09:30:00", "12:30", "1:2:3",
  "#tag", "a #b", "a#b", "#", "a: b", "a:b", "key:", ":x", "a :b", "a\t#b",
  "- item", "-a", "-", "--", "?", "? x", "?x", "---", "--- x", "...", "%x", "@x", "`x`",
  "&anchor", "*alias", "!tag", "|", ">", "'a'", "\"a\"", "a'b", "a\"b", "'a' \"b\"",
  "[[Frank Herbert]]", "[[Auteurs/Ursula K. Le Guin]]", "[a]", "{a}", "a, b", ",",
  " leading", "trailing ", "\ttab", "tab\t", " ", "  ",
  "a\nb", "a\nb\n", "a\n\nb\n\n", " a\nb", "\n\na", "a\n ", "\n", "a\n",
  "a fairly long line of text to pass forty chars\n ",
  "a fairly long line of text to pass forty characters\nand a second line",
  "bell\u0007", "nul\u0000x\u0001", "del\u007f", "nel\u0085",
  "https://example.org/a?b=c#d", "C:\\path", "back\\slash", "50%", "100 %",
];

const alphabet = [
  "a", "b", "Z", "é", "À", "📚", "0", "1", "9", ".", "e", "+", "-", " ", " ", "\t", "\n",
  ":", "#", "?", "\"", "'", "[", "]", "{", "}", ",", "&", "*", "!", "|", ">", "%", "@",
  "`", "~", "\\", "/", "=", "<",
];
function randomString() {
  const len = Math.floor(random() * 9);
  let s = "";
  for (let i = 0; i < len; i++) s += pick(alphabet);
  return s;
}

const keys = ["Statut", "Lu le", "Prêté", "Résumé", "12", "a: b", "pinkha_instant_Lu le", "-x", "#k", "true"];
const numbers = [0, -0, 1, -1, 412, 1.4, 0.1, 0.30000000000000004, -3.5, 123456789.125,
  1e21, 1.5e21, 1e-6, 1e-7, 1.5e-7, 2 ** 53, -(2 ** 60), 5e-324, 1.7976931348623157e308];

const cases = [];
const add = (key, value) => cases.push({ key, value, yaml: stringifyYaml({ [key]: value }) });

for (const s of named) add("Statut", s);
for (const k of keys) add(k, "Lu");
for (const n of numbers) add("Pages", n);
add("Prêté", true);
add("Prêté", false);
add("Genres", []);
add("Genres", ["SF", "Utopie"]);
add("Auteur", ["[[Frank Herbert]]", "[[Auteurs/Ursula K. Le Guin]]"]);
add("Genres", ["true", "12", "", "a: b", "a\nb", "#x", "'q'", "📚"]);
for (let i = 0; i < 1200; i++) add("Statut", randomString());
for (let i = 0; i < 150; i++) {
  const n = Math.floor(random() * 4);
  add("Genres", Array.from({ length: n }, randomString));
}

process.stdout.write(JSON.stringify({ yaml_package: version, cases }, null, 1) + "\n");
