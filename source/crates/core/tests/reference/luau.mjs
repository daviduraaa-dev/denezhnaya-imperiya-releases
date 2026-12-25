// Выполняет исходные модули игры (shared/*.lua, server/*.lua) и пишет эталоны для тестов di_core.
//   node crates/core/tests/reference/luau.mjs "F:\Денежная империя\src" [имя сценария]
// Исходники только читаются. Каждый сценарий <имя>.luau возвращает таблицу и становится <имя>.json рядом с собой.
//
// Это маленький переводчик Luau → JavaScript без зависимостей: ровно то подмножество языка и библиотеки,
// которое нужно этим модулям. Незнакомая конструкция — ошибка, а не молчаливая догадка.
// Таблицы обходятся по порядку вставки: в Roblox порядок ключей-строк не определён, и игра от него не зависит.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// ---------- разбор ----------
const KEYWORDS = new Set(("and break do else elseif end false for function if in local nil not or repeat return then true until while").split(" "));
const SYMBOLS = ["...", "..=", "//=", "+=", "-=", "*=", "/=", "%=", "^=", "->", "::", "==", "~=", "<=", ">=", "..", "//",
	..."+-*/%^#<>=(){}[];:,.?|&"];

function tokenize(src, file) {
	const out = [];
	let i = 0, line = 1;
	const fail = (m) => { throw new Error(`${file}:${line}: ${m}`); };
	while (i < src.length) {
		const c = src[i];
		if (c === "\n") { line++; i++; continue; }
		if (/\s/.test(c)) { i++; continue; }
		if (src.startsWith("--", i)) {
			if (src.startsWith("--[[", i)) {
				const e = src.indexOf("]]", i);
				if (e < 0) fail("незакрытый комментарий");
				line += src.slice(i, e).split("\n").length - 1;
				i = e + 2;
			} else {
				while (i < src.length && src[i] !== "\n") i++;
			}
			continue;
		}
		if (c === '"' || c === "'") {
			let s = "";
			i++;
			while (src[i] !== c) {
				if (src[i] === "\\") {
					const esc = { n: "\n", t: "\t", "\\": "\\", '"': '"', "'": "'" }[src[i + 1]];
					if (esc === undefined) fail("escape \\" + src[i + 1]);
					s += esc;
					i += 2;
				} else {
					if (i >= src.length || src[i] === "\n") fail("незакрытая строка");
					s += src[i++];
				}
			}
			i++;
			out.push({ t: "str", v: s, line });
			continue;
		}
		const num = /^(0x[0-9a-fA-F]+|(\d[\d_]*\.?\d*|\.\d+)([eE][+-]?\d+)?)/.exec(src.slice(i, i + 40));
		if (num) {
			i += num[0].length;
			out.push({ t: "num", v: Number(num[0].replaceAll("_", "")), line });
			continue;
		}
		const name = /^[A-Za-z_]\w*/.exec(src.slice(i, i + 80));
		if (name) {
			i += name[0].length;
			out.push({ t: KEYWORDS.has(name[0]) ? name[0] : "name", v: name[0], line });
			continue;
		}
		const sym = SYMBOLS.find((s) => src.startsWith(s, i));
		if (!sym) fail("символ " + c);
		i += sym.length;
		out.push({ t: sym, line });
	}
	out.push({ t: "eof", line });
	return out;
}

const BINARY = { or: [1, 1], and: [2, 2], "<": [3, 3], ">": [3, 3], "<=": [3, 3], ">=": [3, 3], "~=": [3, 3], "==": [3, 3],
	"..": [5, 4], "+": [6, 6], "-": [6, 6], "*": [7, 7], "/": [7, 7], "//": [7, 7], "%": [7, 7], "^": [10, 9] };
const UNARY = 8;

// Выражение: { js, multi } — multi значит, что js даёт массив значений (вызов или «...»).
function compile(src, file) {
	const toks = tokenize(src, file);
	let p = 0;
	let temp = 0;
	const at = (t) => toks[p].t === t;
	const fail = (m) => { throw new Error(`${file}:${toks[p].line}: ${m}, а стоит ${toks[p].t} ${toks[p].v ?? ""}`); };
	const take = (t) => (at(t) ? toks[p++] : null);
	const need = (t) => take(t) ?? fail("нужно " + t);
	const id = (n) => "$" + n;
	const one = (e) => (e.multi ? `(${e.js})[0]` : e.js);
	const str = JSON.stringify;

	// типы только пропускаются
	function type() {
		do {
			if (take("{")) {
				while (!take("}")) {
					if (at("eof")) fail("тип");
					if (at("{")) type(); else p++;
				}
			} else if (take("(")) {
				while (!take(")")) { type(); take(","); }
				if (take("->")) type();
			} else {
				if (!take("nil")) need("name");
				while (take(".")) need("name");
			}
			while (take("?"));
		} while (take("|") || take("&"));
	}
	function args() { // список выражений → тело JS-массива
		const list = [expr()];
		while (take(",")) list.push(expr());
		return list.map((e, i) => (e.multi && i === list.length - 1 ? "..." + e.js : one(e))).join(", ");
	}
	function func(self) {
		need("(");
		const names = self ? ["$self"] : [];
		while (!at(")")) {
			if (take("...")) { names.push("...va"); if (take(":")) type(); break; }
			names.push(id(need("name").v));
			if (take(":")) type();
			if (!take(",")) break;
		}
		need(")");
		if (take(":")) type();
		const body = block();
		need("end");
		return `((${names.join(", ")}) => {${body} return [];})`;
	}
	function table() {
		need("{");
		const parts = [];
		while (!take("}")) {
			if (take("[")) {
				const k = one(expr());
				need("]"); need("=");
				parts.push(`t.set(${k}, ${one(expr())});`);
			} else if (at("name") && toks[p + 1].t === "=") {
				const k = str(toks[p].v);
				p += 2;
				parts.push(`t.set(${k}, ${one(expr())});`);
			} else {
				const e = expr();
				parts.push(e.multi && (at("}") || toks[p + 1].t === "}") ? `t.push(...${e.js});` : `t.push(${one(e)});`);
			}
			if (!take(",") && !take(";") && !at("}")) fail("таблица");
		}
		return { js: `L.table((t) => {${parts.join(" ")}})` };
	}
	function primary() {
		let e;
		if (at("name")) e = { js: id(toks[p++].v), place: true };
		else if (take("(")) { e = { js: `(${one(expr())})` }; need(")"); }
		else fail("выражение");
		for (;;) {
			if (take(".")) { const k = str(need("name").v); e = { js: `L.get(${one(e)}, ${k})`, obj: one(e), key: k, place: true }; }
			else if (take("[")) { const k = one(expr()); need("]"); e = { js: `L.get(${one(e)}, ${k})`, obj: one(e), key: k, place: true }; }
			else if (take(":")) {
				const m = str(need("name").v);
				need("(");
				const a = at(")") ? "" : args();
				need(")");
				e = { js: `L.method(${one(e)}, ${m}, [${a}])`, multi: true };
			} else if (take("(")) {
				const a = at(")") ? "" : args();
				need(")");
				e = { js: `L.call(${one(e)}, [${a}])`, multi: true };
			} else if (at("str") || (at("{") && e.place)) {
				fail("вызов без скобок не поддержан");
			} else return e;
		}
	}
	function simple() {
		if (at("num") || at("str")) return { js: str(toks[p++].v) };
		if (take("nil")) return { js: "undefined" };
		if (take("true")) return { js: "true" };
		if (take("false")) return { js: "false" };
		if (take("...")) return { js: "va", multi: true };
		if (take("function")) return { js: func() };
		if (at("{")) return table();
		if (take("if")) {
			const c = one(expr());
			need("then");
			const a = one(expr());
			if (at("elseif")) { toks[p] = { ...toks[p], t: "if" }; return { js: `(L.ok(${c}) ? ${a} : ${one(simple())})` }; }
			need("else");
			return { js: `(L.ok(${c}) ? ${a} : ${one(expr())})` };
		}
		return primary();
	}
	function expr(limit = 0) {
		let left;
		if (take("not")) left = { js: `(!L.ok(${one(expr(UNARY))}))` };
		else if (take("-")) left = { js: `L.neg(${one(expr(UNARY))})` };
		else if (take("#")) left = { js: `L.len(${one(expr(UNARY))})` };
		else {
			left = simple();
			while (take("::")) { type(); left = { js: one(left) }; }
		}
		for (;;) {
			const op = toks[p].t;
			const prio = BINARY[op];
			if (!prio || prio[0] <= limit) return left;
			p++;
			const a = one(left), b = one(expr(prio[1]));
			if (op === "and") left = { js: `((x) => L.ok(x) ? ${b} : x)(${a})` };
			else if (op === "or") left = { js: `((x) => L.ok(x) ? x : ${b})(${a})` };
			else if (op === "==") left = { js: `(${a} === ${b})` };
			else if (op === "~=") left = { js: `(${a} !== ${b})` };
			else left = { js: `L.op[${str(op)}](${a}, ${b})` };
		}
	}
	function assign(target, value) {
		if (!target.place) fail("присваивание");
		return target.key ? `L.set(${target.obj}, ${target.key}, ${value});` : `${target.js} = ${value};`;
	}
	function statement() {
		if (take("local")) {
			if (take("function")) { const n = id(need("name").v); return `const ${n} = ${func()};`; }
			const names = [];
			do {
				const n = need("name").v;
				names.push(n === "_" ? `_${++temp}` : id(n)); // «_» может повторяться
				if (take(":")) type();
			} while (take(","));
			return `let [${names.join(", ")}] = [${take("=") ? args() : ""}];`;
		}
		if (take("function")) {
			let target = { js: id(need("name").v), place: true };
			const field = () => { const k = str(need("name").v); target = { js: `L.get(${target.js}, ${k})`, obj: target.js, key: k, place: true }; };
			while (take(".")) field();
			const method = take(":");
			if (method) field();
			return assign(target, func(method));
		}
		if (take("if")) {
			let js = `if (L.ok(${one(expr())})) {`;
			need("then");
			js += block();
			while (take("elseif")) { js += `} else if (L.ok(${one(expr())})) {`; need("then"); js += block(); }
			if (take("else")) js += "} else {" + block();
			need("end");
			return js + "}";
		}
		if (take("while")) { const c = one(expr()); need("do"); const b = block(); need("end"); return `while (L.ok(${c})) {${b}}`; }
		if (take("do")) { const b = block(); need("end"); return `{${b}}`; }
		if (take("for")) {
			const names = [id(need("name").v)];
			if (take("=")) {
				const [a, b] = [one(expr()), (need(","), one(expr()))];
				const step = take(",") ? one(expr()) : "1";
				need("do");
				const body = block();
				need("end");
				const [i, end, by] = [`i${++temp}`, `e${temp}`, `s${temp}`];
				return `for (let ${i} = ${a}, ${end} = ${b}, ${by} = ${step}; ${by} > 0 ? ${i} <= ${end} : ${i} >= ${end}; ${i} += ${by}) { let ${names[0]} = ${i}; ${body}}`;
			}
			while (take(",")) names.push(id(need("name").v));
			need("in");
			const src = one(expr());
			need("do");
			const body = block();
			need("end");
			// `_` может повторяться в разных циклах, но внутри одного — нет
			return `for (let [${names.join(", ")}] of L.pairs(${src})) {${body}}`;
		}
		if (take("return")) {
			const v = at("end") || at("else") || at("elseif") || at("eof") ? "" : args();
			take(";");
			return `return [${v}];`;
		}
		if (take("break")) return "break;";
		if (at("name") && toks[p].v === "continue" && !["=", ".", "(", ",", "["].includes(toks[p + 1].t)) { p++; return "continue;"; }
		const target = primary();
		const op = /^(\.\.|\/\/|[-+*/%^])=$/.exec(toks[p].t);
		if (op) { p++; return assign(target, `L.op[${str(op[1])}](${target.js}, ${one(expr())})`); }
		if (at("=") || at(",")) {
			const targets = [target];
			while (take(",")) targets.push(primary());
			need("=");
			const v = args();
			if (targets.length === 1) return assign(target, `[${v}][0]`);
			const tmp = `m${++temp}`;
			return `const ${tmp} = [${v}]; ` + targets.map((t, i) => assign(t, `${tmp}[${i}]`)).join(" ");
		}
		if (!target.multi) fail("оператор");
		return target.js + ";";
	}
	function block() {
		let js = "\n";
		while (!["end", "else", "elseif", "until", "eof"].includes(toks[p].t)) {
			js += statement() + "\n";
			take(";");
		}
		return js;
	}
	const body = block();
	if (!at("eof")) fail("конец файла");
	return body;
}

// ---------- среда выполнения ----------
class Table {
	map = new Map();
	count = 0; // длина с прошлого раза: обычно верна или почти верна
	get size() {
		while (this.count > 0 && !this.map.has(this.count)) this.count--;
		while (this.map.has(this.count + 1)) this.count++;
		return this.count;
	}
	get(k) {
		const v = this.map.get(k);
		const index = v === undefined && this.meta?.map.get("__index");
		if (!index) return v;
		return index instanceof Table ? index.get(k) : index(this, k)[0];
	}
	set(k, v) {
		if (k === undefined || Number.isNaN(k)) throw new Error("ключ nil или NaN");
		if (v === undefined) this.map.delete(k); else this.map.set(k, v);
	}
	splice(at, remove, ...vs) { // массивная часть
		const list = Array.from({ length: this.size }, (_, i) => this.map.get(i + 1));
		const out = list.splice(at - 1, remove, ...vs);
		for (let i = 1; i <= Math.max(list.length, this.size); i++) this.set(i, list[i - 1]);
		return out[0];
	}
	push(...vs) { let n = this.size; for (const v of vs) this.set(++n, v); }
}
const num = (x) => { if (typeof x !== "number") throw new Error("не число: " + x); return x; };
const same = (a, b) => { if (typeof a !== typeof b || !["number", "string"].includes(typeof a)) throw new Error(`сравнение ${a} и ${b}`); };
const text = (x) => { if (typeof x !== "string" && typeof x !== "number") throw new Error("не строка: " + x); return String(x); };
const L = {
	ok: (x) => x !== undefined && x !== false,
	table: (fill) => { const t = new Table(); fill(t); return t; },
	get(o, k) { if (!(o instanceof Table)) throw new Error(`поле ${k} у ${o}`); return o.get(k); },
	set(o, k, v) { if (!(o instanceof Table)) throw new Error(`поле ${k} у ${o}`); o.set(k, v); },
	call(f, a) { if (typeof f !== "function") throw new Error("вызов " + f); return f(...a); },
	method(o, name, a) {
		return L.call(typeof o === "string" ? strings[name] : L.get(o, name), [o, ...a]);
	},
	len: (o) => (typeof o === "string" ? Buffer.byteLength(o) : o.size),
	neg: (x) => -num(x),
	*pairs(o) {
		if (!(o instanceof Table)) throw new Error("обход " + o);
		const n = o.size;
		for (let i = 1; i <= n; i++) yield [i, o.map.get(i)];
		for (const [k, v] of [...o.map]) if (!(Number.isInteger(k) && k >= 1 && k <= n)) yield [k, v];
	},
	op: {
		"+": (a, b) => num(a) + num(b), "-": (a, b) => num(a) - num(b), "*": (a, b) => num(a) * num(b), "/": (a, b) => num(a) / num(b),
		"//": (a, b) => Math.floor(num(a) / num(b)),
		"%": (a, b) => num(a) - Math.floor(a / num(b)) * b,
		// как виртуальная машина Luau: степени 2, 3 и 0.5 — умножением и корнем
		"^": (a, b) => (num(b) === 2 ? num(a) * a : num(b) === 3 ? num(a) * a * a : num(b) === 0.5 ? Math.sqrt(num(a)) : Math.pow(num(a), b)),
		"..": (a, b) => text(a) + text(b),
		"<": (a, b) => (same(a, b), a < b), ">": (a, b) => (same(a, b), a > b),
		"<=": (a, b) => (same(a, b), a <= b), ">=": (a, b) => (same(a, b), a >= b),
	},
};
// как printf: ровная половина — к чётной цифре, а toFixed округляет её вверх
function fixed(v, digits) {
	const exact = Math.abs(v).toFixed(digits + 40).slice(0, -40), rest = Math.abs(v).toFixed(digits + 40).slice(-40);
	const tie = /^50*$/.test(rest) && "02468".includes(exact.at(-1));
	return tie ? (v < 0 ? "-" : "") + exact.replace(/\.$/, "") : v.toFixed(digits);
}
const strings = {
	byte: (s, i) => [Buffer.from(s)[i - 1]],
	sub(s, from, to) {
		const b = Buffer.from(s);
		return [b.subarray(from - 1, to ?? b.length).toString()];
	},
	reverse: (s) => [[...s].reverse().join("")],
	match(s, pattern) { // ключи «товар@город» из News.lua и перевозчики из Freight.lua
		const known = { "^(.-)@(%d+)$": /^(.*?)@(\d+)$/, "^(hire):(%d+):([^:]+):([^:]+)$": /^(hire):(\d+):([^:]+):([^:]+)$/, "^([^:]+):([^:]+)$": /^([^:]+):([^:]+)$/ }[pattern];
		if (!known) throw new Error("match " + pattern);
		return known.exec(s)?.slice(1) ?? [];
	},
	gsub(s, pattern, to) { // только шаблоны из классов %d, скобок и якорей
		if (!/^(\^?)( |%d|\(|\))+$/.test(pattern)) throw new Error("gsub " + pattern);
		let n = 0;
		const re = new RegExp(pattern.replaceAll("%d", "\\d"), pattern.startsWith("^") ? "" : "g");
		const out = s.replace(re, (_, ...g) => (n++, to.replace(/%(\d)/g, (_, i) => g[i - 1])));
		return [out, n];
	},
	format(f, ...a) {
		let i = 0;
		return [f.replace(/%(%|s|\.(\d)f|([+0]?)(\d*)d)/g, (_, spec, digits, flag, width) => {
			if (spec === "%") return "%";
			if (spec === "s") return text(a[i++]);
			const v = num(a[i++]);
			if (digits) return fixed(v, Number(digits));
			if (!Number.isInteger(v)) throw new Error("%d дробного " + v);
			if (flag === "+") return (v < 0 ? "-" : "+") + Math.abs(v);
			return flag === "0" ? String(v).padStart(Number(width), "0") : String(v).padStart(Number(width || 0));
		})];
	},
};
const lib = (o) => L.table((t) => { for (const k in o) t.set(k, o[k]); });
const raw = (t) => { if (!(t instanceof Table)) throw new Error("не таблица: " + t); return t.map; };

// ---------- Random, math.noise и Vector3 из Roblox: как в random.rs и noise.rs ----------
const u64 = (x) => BigInt.asUintN(64, x);
function random(seed) { // seed — число или BigInt
	let state = 0n;
	const next = () => {
		const old = state;
		state = u64(old * 6364136223846793005n + 105n);
		const x = Number(u64((old >> 18n) ^ old) >> 27n & 0xffffffffn), r = Number(old >> 59n);
		return ((x >>> r) | (x << (-r & 31))) >>> 0;
	};
	next();
	state = u64(state + BigInt(seed));
	next();
	const number = () => { const low = BigInt(next()); return Number(low | BigInt(next()) << 32n) / 2 ** 64; };
	return lib({
		NextNumber: (_, a = 0, b = 1) => { const k = number(); return [a === 0 && b === 1 ? k : a * (1 - k) + b * k]; },
		NextInteger: (_, a, b) => [a + Number(BigInt(b - a + 1) * BigInt(next()) >> 32n)],
	});
}
const rust = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "../../src/noise.rs"), "utf8");
const numbers = (name) => {
	const start = rust.indexOf("= [", rust.indexOf(name));
	return rust.slice(start, rust.indexOf("\n];", start)).match(/-?\d+(\.\d+)?/g).map(Number);
};
const HASH = numbers("const HASH"), GRADIENT = numbers("const GRADIENT");
const f = Math.fround;
function noise(x, y = 0, z = 0) {
	const p = [f(x), f(y), f(z)];
	const [xi, yi, zi] = p.map((v) => Math.floor(v) & 255);
	const [xf, yf, zf] = p.map((v) => f(v - Math.floor(v)));
	const fade = (t) => f(f(f(t * t) * t) * f(f(t * f(f(t * 6) - 15)) + 10));
	const lerp = (t, a, b) => f(a + f(t * f(b - a)));
	const [u, v, w] = [fade(xf), fade(yf), fade(zf)];
	const gradient = (h, ...at) => { const g = (h & 15) * 3; return f(f(f(GRADIENT[g] * at[0]) + f(GRADIENT[g + 1] * at[1])) + f(GRADIENT[g + 2] * at[2])); };
	const next = (i, shift) => (HASH[i] + shift) & 255;
	const a = next(xi, yi), b = next(xi + 1, yi);
	const [aa, ab, ba, bb] = [next(a, zi), next(a + 1, zi), next(b, zi), next(b + 1, zi)];
	const edge = (i, j, y, z) => lerp(u, gradient(HASH[i], xf, y, z), gradient(HASH[j], f(xf - 1), y, z));
	const near = lerp(v, edge(aa, ba, yf, zf), edge(ab, bb, f(yf - 1), zf));
	const far = lerp(v, edge(aa + 1, ba + 1, yf, f(zf - 1)), edge(ab + 1, bb + 1, f(yf - 1), f(zf - 1)));
	return [lerp(w, near, far)];
}
class Vector3 extends Table {
	constructor(x, y, z) {
		super();
		const v = [x, y, z].map(f);
		const square = v.map((a) => f(a * a));
		["X", "Y", "Z"].forEach((k, i) => this.set(k, v[i]));
		this.set("Magnitude", f(Math.sqrt(f(f(square[0] + square[1]) + square[2]))));
		this.v = v;
	}
}
for (const [op, act] of [["+", (a, b) => a + b], ["-", (a, b) => a - b]]) {
	const numeric = L.op[op];
	L.op[op] = (a, b) => (a instanceof Vector3 ? new Vector3(...a.v.map((x, i) => act(x, b.v[i]))) : numeric(a, b));
}
// Генератор части игрового дня — как `Random::part` в random.rs.
function part(seed, ...ids) {
	let h = BigInt(seed);
	for (const id of ids) {
		h = u64((h ^ BigInt(id)) + 0x9e3779b97f4a7c15n);
		h = u64((h ^ (h >> 30n)) * 0xbf58476d1ce4e5b9n);
		h = u64((h ^ (h >> 27n)) * 0x94d049bb133111ebn);
		h ^= h >> 31n;
	}
	return random(h);
}

const globals = {
	math: lib({
		pi: Math.PI, sqrt: (x) => [Math.sqrt(num(x))], ceil: (x) => [Math.ceil(num(x))], cos: (x) => [Math.cos(num(x))],
		sin: (x) => [Math.sin(num(x))], noise: (...a) => noise(...a.map(num)),
		log: (x) => [Math.log(num(x))], exp: (x) => [Math.exp(num(x))],
		huge: Infinity, floor: (x) => [Math.floor(num(x))], abs: (x) => [Math.abs(num(x))],
		max: (...a) => [a.map(num).reduce((m, x) => (x > m ? x : m))], min: (...a) => [a.map(num).reduce((m, x) => (x < m ? x : m))],
		clamp: (x, a, b) => [num(x) < num(a) ? a : x > num(b) ? b : x],
	}),
	string: lib(strings),
	utf8: lib({ offset: (s, n) => [Buffer.byteLength([...s].slice(0, n - 1).join("")) + 1] }),
	error: (m) => { throw new Error(m); },
	table: lib({
		insert: (t, v, extra) => { if (extra === undefined) t.push(v); else t.splice(v, 0, extra); return []; },
		clone: (t) => { const out = new Table(); for (const [k, v] of t.map) out.set(k, v); return [out]; },
		remove: (t, at) => [t.splice(at ?? t.size, 1)],
		move: (t, from, to, at, into) => { for (let i = from; i <= to; i++) into.set(at + i - from, t.get(i)); return [into]; },
		concat: (t, sep) => [[...L.pairs(t)].map(([, v]) => text(v)).join(sep)],
		find: (t, v) => [[...L.pairs(t)].find(([, x]) => x === v)?.[0]],
		sort: (t, less) => { const before = less ? (a, b) => L.ok(less(a, b)[0]) : (a, b) => a < b;
			const v = [...L.pairs(t)].map((x) => x[1]).sort((a, b) => (before(a, b) ? -1 : before(b, a) ? 1 : 0)); v.forEach((x, i) => t.set(i + 1, x)); return []; },
	}),
	setmetatable: (t, meta) => { raw(t); t.meta = meta; return [t]; },
	rawget: (t, k) => [raw(t).get(k)],
	rawset: (t, k, v) => { raw(t); t.set(k, v); return [t]; },
	next: (t) => [...raw(t)][0] ?? [],
	tonumber: (x) => { const v = typeof x === "string" && x.trim() !== "" ? Number(x) : x; return [typeof v === "number" && !Number.isNaN(v) ? v : undefined]; },
	Random: lib({ new: (seed) => [random(seed ?? 0)], part: (...a) => [part(...a)] }),
	Vector3: lib({ new: (x = 0, y = 0, z = 0) => [new Vector3(x, y, z)] }),
	Color3: lib({ fromRGB: (...a) => [L.table((t) => t.push(...a))] }),
	type: (x) => [x === undefined ? "nil" : x instanceof Table ? "table" : typeof x],
	tostring: (x) => [x === undefined ? "nil" : String(x)],
	select: (n, ...a) => a.slice(num(n) - 1),
	assert: (x, m) => { if (!L.ok(x)) throw new Error(m ?? "assert"); return [x]; },
};
globals.typeof = globals.type;

const [source, only] = process.argv.slice(2);
if (!source) throw new Error("нужен путь к папке src исходной игры");
const here = path.dirname(fileURLToPath(import.meta.url));
const cache = new Map();
function run(file) {
	const names = Object.keys(globals).map((n) => "$" + n);
	let source = fs.readFileSync(file, "utf8");
	// единственное место, где карта зависит от порядка ключей: он снят в Studio, см. sort_as_luau в firms.rs
	if (path.basename(file) === "CityGen.lua") source = source.replace("for kind, offers in plants do", "for kind, offers in table.hashed(plants) do");
	const code = compile(source, path.basename(file));
	return new Function("L", ...names, "$require", "$script", code)(L, ...Object.values(globals), require, script)[0];
}
// require(script.Parent.X) в модулях и require("X") в сценариях рядом
const shared = ["Config", "Templates", "Research", "Cosmetics", "Products", "Region", "CityGen", "Rules", "Market"];
const server = ["Economy", "Sim", "Npc", "Cities", "News", "Bank", "PrivateBank", "Exchange", "Freight", "PlayerData"];
const names = (list) => lib(Object.fromEntries(list.map((n) => [n, n])));
const script = lib({ Parent: names([...shared, ...server]) });
// службы сети: новости рассылает сервер Roblox, хранилище — память самих модулей; игроков задаёт сценарий
const service = { ReplicatedStorage: lib({ Shared: names(shared) }), HttpService: lib({}), MessagingService: lib({}), DataStoreService: lib({}), Players: lib({}) };
globals.game = lib({ JobId: "", GetService: (_, name) => [service[name] ?? (() => { throw new Error("служба " + name); })()] });
// часы сценария: os.now, секунд
globals.os = lib({ now: 0, time: () => [globals.os.get("now")], clock: () => [globals.os.get("now")] });
globals.task = lib({ spawn: (run, ...a) => { run(...a); return []; } });
globals.pcall = () => []; // только рассылка новостей и доступ к DataStore: их здесь нет
globals.table.set("hashed", (t) => {
	const keys = [...t.map.keys()];
	const cell = (k) => (k === "farm" || k === "quarry" ? 1 : 0);
	if (keys.length === 2) {
		const [a, b] = keys.map(cell);
		if (a > b || (a === 1 && b === 1)) keys.reverse();
	} else {
		const order = ["factory", "quarry", "petrochem", "farm"];
		keys.sort((a, b) => order.indexOf(a) - order.indexOf(b));
	}
	return [lib(Object.fromEntries(keys.map((k) => [k, t.get(k)])))];
});
function require(name) {
	if (!cache.has(name)) {
		const dir = shared.includes(name) ? "shared" : "server";
		cache.set(name, run(path.join(source, dir, name + ".lua")));
	}
	return [cache.get(name)];
}
function json(v) {
	if (typeof v === "number" && !Number.isFinite(v)) throw new Error("в JSON попало " + v);
	if (!(v instanceof Table)) return v;
	const n = v.size;
	if (n > 0 && n !== v.map.size) throw new Error("смешанная таблица");
	if (n > 0) return Array.from({ length: n }, (_, i) => json(v.map.get(i + 1)));
	return Object.fromEntries([...v.map].map(([k, x]) => [k, json(x)]));
}
for (const [name, dir] of [["data", "."], ["formulas", "."], ["economy", "../economy"], ["finance", "../finance"]]) {
	if (only && only !== name) continue;
	// Сценарии меняют население городов, реестры и часы. Каждый начинает с чистого мира.
	cache.clear();
	globals.os.set("now", 0);
	const file = path.join(here, dir, name + ".json");
	const value = json(run(path.join(here, dir, name + ".luau")));
	// одна запись — одна строка: удобно сравнивать изменения
	const entry = (x) => (Array.isArray(x) ? "[\n" + x.map((r) => "    " + JSON.stringify(r)).join(",\n") + "\n  ]" : JSON.stringify(x));
	const body = Object.entries(value).map(([k, x]) => `  ${JSON.stringify(k)}: ${entry(x)}`).join(",\n");
	fs.writeFileSync(file, `{\n${body}\n}\n`);
	console.log(file);
}
