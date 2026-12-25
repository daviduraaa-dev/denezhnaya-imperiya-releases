// Собирает части вывода studio.luau в reference.json: раздел → список, одна запись на строку.
//   node crates/core/tests/country/merge.mjs <файл части>...      (порядок файлов не важен)
import fs from "node:fs";

const parts = process.argv.slice(2).map((file) => {
	const lines = fs.readFileSync(file, "utf8").split(/\r?\n/);
	const end = lines.findIndex((l) => /^#(next|end) \d+$/.test(l));
	if (end < 0) throw new Error(`${file}: нет строки #next или #end`);
	const [mark, n] = lines[end].slice(1).split(" ");
	// номер первой строки: следующая часть начинается с #next, последняя кончается на #end
	return { rows: lines.slice(0, end), from: (mark === "end" ? Number(n) + 1 : Number(n)) - end, last: mark === "end" };
}).sort((a, b) => a.from - b.from);

let next = 1;
const sections = new Map();
for (const part of parts) {
	if (part.from !== next) throw new Error(`разрыв: ждали строку ${next}, часть начинается с ${part.from}`);
	next += part.rows.length;
	for (const row of part.rows) {
		const tab = row.indexOf("\t");
		const name = row.slice(0, tab);
		if (!sections.has(name)) sections.set(name, []);
		sections.get(name).push(JSON.stringify(JSON.parse(row.slice(tab + 1))));
	}
}
if (!parts.at(-1)?.last) throw new Error("нет последней части (#end)");

const body = [...sections].map(([name, rows]) => `${JSON.stringify(name)}: [\n${rows.join(",\n")}\n]`);
const out = new URL("reference.json", import.meta.url);
fs.writeFileSync(out, `{\n${body.join(",\n")}\n}\n`);
console.log([...sections].map(([name, rows]) => `${name} ${rows.length}`).join(", "));
