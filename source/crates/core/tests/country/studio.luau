-- Эталон карты и правил для tests/country. Снимается в Roblox Studio: переводчик tests/reference/luau.mjs
-- не знает Random, math.noise, Vector3 (f32) и порядок обхода таблиц Roblox.
--
-- Как снять: открыть в Studio КОПИЮ места с исходными модулями (режим Edit, место не сохранять) и выполнить этот файл.
-- Вывод Studio ограничен ~100 000 знаков, поэтому строки остаются в _G, а вывод забирается частями:
--   return _G.diReference(1)   → последняя строка «#next N» → return _G.diReference(N) → … → «#end»
-- Сохранённые части собирает merge.mjs. Скрипт только читает модули и ничего не создаёт в месте.

local Shared = game:GetService("ReplicatedStorage"):WaitForChild("Shared")
local Config, Region, Rules = require(Shared.Config), require(Shared.Region), require(Shared.Rules)

---------------------------------------------------------------------------
-- запись: строка вывода — «раздел \t JSON»
---------------------------------------------------------------------------
local lines = {}
local function json(v): string
	local t = type(v)
	if v == nil then
		return "null"
	elseif t == "boolean" then
		return tostring(v)
	elseif t == "number" then
		return if v == math.floor(v) and math.abs(v) < 2 ^ 53 then string.format("%d", v) else string.format("%.17g", v)
	elseif t == "string" then
		return '"' .. v:gsub('[\\"]', "\\%0") .. '"'
	end
	local out = {}
	if v.n then -- список, в котором могут быть nil: L(...)
		for i = 1, v.n do
			out[i] = json(v[i])
		end
		return "[" .. table.concat(out, ",") .. "]"
	end
	for k, x in v do
		table.insert(out, json(k) .. ":" .. json(x))
	end
	table.sort(out)
	return "{" .. table.concat(out, ",") .. "}"
end
local function L(...)
	return { n = select("#", ...), ... }
end
local function list(t, f)
	local out = { n = 0 }
	for _, x in t or {} do
		out.n += 1
		out[out.n] = if f then f(x) else x
	end
	return out
end
local function add(section: string, v)
	table.insert(lines, section .. "\t" .. json(v))
end

-- 32-битная свёртка целых: помещается в f64 без потерь
local function hasher()
	local h = 7
	return function(v: number?)
		if v then
			h = (h * 1000003 + v) % 4294967291
		end
		return h
	end
end
-- свёртка чисел f64 бит в бит
local scratch = buffer.create(8)
local function bitHasher()
	local h = hasher()
	return function(v: number?)
		if v then
			buffer.writef64(scratch, 0, v)
			h(buffer.readu32(scratch, 0))
			h(buffer.readu32(scratch, 4))
		end
		return h()
	end
end

local ZONES = { "center", "residential", "industrial", "suburb", "coast", "farmland", "forest", "hills" }
local DECOR = { "tower", "midrise", "houses", "warehouse", "park", "barn", "trees", "rocks" }
local KINDS = { "housing", "office", "mall", "clinic" }
local products = Config.ProductOrder
local depositNo, firmNo = {}, {}
for i, d in Region.Deposits do
	depositNo[d.id] = i
end
for i, f in Region.NpcFirms do
	firmNo[f.id] = i
end

---------------------------------------------------------------------------
-- Random и math.noise
---------------------------------------------------------------------------
add("build", version())
for _, seed in { 0, 1, 2, 42, 1990, 13941, 2 ^ 31, 2 ^ 32 + 5, -1, -1990 } do
	local r = Random.new(seed)
	local row = L(seed)
	local function put(v)
		row.n += 1
		row[row.n] = v
	end
	for _ = 1, 8 do
		put(r:NextNumber())
		put(r:NextInteger(1, 6))
		put(r:NextInteger(-200, 200))
		put(r:NextNumber(-0.08, 0.08))
		put(r:NextNumber(15000, 60000))
	end
	add("random", row)
end
do
	local rng = Random.new(77)
	for i = 1, 400 do
		local k = if i <= 200 then 8 else 3000
		local x, y, z = rng:NextNumber(-k, k), rng:NextNumber(-k, k), rng:NextNumber(-k, k)
		add("noise", L(x, y, z, math.noise(x, y, z)))
	end
end

---------------------------------------------------------------------------
-- Страна
---------------------------------------------------------------------------
for _, c in Region.Cities do
	add("cities", {
		id = c.id, name = c.name, profile = c.profile, tier = c.tier, desc = c.desc, size = c.n,
		x = c.geo.X, z = c.geo.Z, population = c.population, wealth = c.wealth, priceIndex = c.priceIndex,
		landBase = c.landBase, density = c.density, temp = c.climate.temp, hum = c.climate.hum, fert = c.climate.fert,
		port = c.port == true, coastal = c.coastal == true, generated = c.generated == true,
		demandMul = c.demandMul or {},
		districts = list(c.districts, function(d)
			return L(d[1], d[2], d[3], d[4], d[5])
		end),
		water = list(c.water, list), mountains = list(c.mountains, list),
		firstId = c.firstId, originX = c.origin.X, originZ = c.origin.Z,
	})
end
for _, d in Region.Deposits do
	add("deposits", L(d.id, d.city, d.resource, d.x, d.z, d.richness, d.reserve, d.hidden == true, d.late == true, d.plot))
end
for _, f in Region.NpcFirms do
	add("firms", L(f.id, f.name, f.city, f.zone, f.kind, f.plot, list(f.offers, function(o)
		return L(o.product, o.price, o.quality, o.perDay)
	end), list(f.retail, function(o)
		return L(o.product, o.price, o.quality, o.brand)
	end)))
end

-- все клетки всех городов: свёртка каждого поля по городу
local FIELDS = { "zone", "district", "water", "shore", "hidden", "land", "price", "fert", "temp", "hum", "decor", "deposit", "npc", "place" }
for ci, c in Region.Cities do
	Region.ensureCity(ci)
	local h = {}
	for _, k in FIELDS do
		h[k] = hasher()
	end
	for id = c.firstId, c.lastId do
		local p = Region.Plots[id]
		h.zone(table.find(ZONES, p.zone))
		h.district(p.district)
		h.water(if p.water then 1 else 0)
		h.shore(if p.shore then 1 else 0)
		h.hidden(if p.hidden then 1 else 0)
		h.land(p.land)
		h.price(p.price)
		h.fert(p.fert)
		h.temp(p.temp + 1000)
		h.hum(p.hum)
		h.decor(p.decor and table.find(DECOR, p.decor) or 0)
		h.deposit(p.deposit and depositNo[p.deposit] or 0)
		h.npc(p.npc and firmNo[p.npc] or 0)
		h.place(p.pos.X + 100000)
		h.place(p.pos.Z + 100000)
		h.place(p.gx * 100 + p.gy)
	end
	local row = { n = #FIELDS }
	for i, k in FIELDS do
		row[i] = h[k]()
	end
	add("cells", row)
end

-- Дороги. World.lua решает это на месте, пока строит детали, поэтому сам счёт повторён: buildStreets и cityCenter.
for _, c in Region.Cities do
	local mid = c.mid
	local function landAt(gx: number, gy: number): boolean
		if gx < 1 or gy < 1 or gx > c.n or gy > c.n then
			return false
		end
		return not Region.Plots[c.firstId + (gy - 1) * c.n + gx - 1].water
	end
	local runs, bridges = { n = 0 }, { n = 0 }
	for _, horizontal in { true, false } do
		local runStart = nil
		for i = 1, c.n + 1 do
			local ok = false
			if i <= c.n then
				local a = if horizontal then landAt(i, mid) or landAt(i, mid + 1) else landAt(mid, i) or landAt(mid + 1, i)
				local function shore(dir: number): boolean
					for j = 1, 4 do
						local k = i + dir * j
						if (if horizontal then landAt(k, mid) or landAt(k, mid + 1) else landAt(mid, k) or landAt(mid + 1, k)) then
							return true
						end
					end
					return false
				end
				ok = a or (shore(-1) and shore(1))
				if ok and not a then
					bridges.n += 1
					bridges[bridges.n] = L(horizontal, i)
				end
			end
			if ok and not runStart then
				runStart = i
			elseif not ok and runStart then
				runs.n += 1
				runs[runs.n] = L(horizontal, runStart, i)
				runStart = nil
			end
		end
	end
	local function line(v: number): number
		local k = math.clamp(math.floor((v + c.half) / Region.CELL + 0.5), 1, c.n - 1)
		return k * Region.CELL - c.half
	end
	add("roads", L(c.mid, c.hw, line(c.districts[1][3]), line(c.districts[1][4]), runs, bridges))
end

-- по городу: ближайший порт, средняя зарплата, расстояния до всех городов и спрос на все товары
for ci, c in Region.Cities do
	local dist, demand = bitHasher(), bitHasher()
	for j in Region.Cities do
		dist(Region.cityDistance(ci, j))
	end
	for _, id in products do
		demand(Region.demand(ci, id))
	end
	add("cityMath", L(Region.port(ci), Rules.baseWage(c), dist(), demand()))
	add("carriers", list(Rules.carriersOf(ci), function(k)
		return L(k.name, k.kind, k.speed, k.price)
	end))
end
do
	local rng = Random.new(5)
	for i = 1, 300 do
		local c = Region.Cities[if i <= 100 then rng:NextInteger(1, 4) else rng:NextInteger(1, 200)]
		local r = c.half + 900
		local pos = c.origin + Vector3.new(math.floor(rng:NextNumber(-r, r)), 0, math.floor(rng:NextNumber(-r, r)))
		add("points", L(pos.X, pos.Z, Region.cellAt(pos), Region.cityAt(pos)))
	end
end

---------------------------------------------------------------------------
-- Правила
---------------------------------------------------------------------------
local reasonNo, reasons = {}, {}
local function code(ok: boolean, reason: string?): number
	if ok then
		return 0
	end
	local r = reason or "?"
	if not reasonNo[r] then
		table.insert(reasons, r)
		reasonNo[r] = #reasons
	end
	return reasonNo[r]
end
local function bits(t, f): string
	local out = {}
	for i, x in t do
		out[i] = if f(x) then "1" else "0"
	end
	return table.concat(out)
end

local buildingOrder = Config.BuildingOrder
local unitOrder = { "purchase", "crop", "livestock", "mining", "logging", "quarrying", "manufacture", "sales", "retail", "advertise", "research", "fleet", "bankdep", "banklend", "bankmort" }
for _, u in unitOrder do
	for bi = 0, #buildingOrder do
		add("allowed", L(u, buildingOrder[bi], bits(products, function(id)
			return Rules.productAllowed(u, id, nil, buildingOrder[bi])
		end)))
	end
end

local plots, seen = {}, {}
local function pick(id: number?)
	if id and not seen[id] then
		seen[id] = true
		table.insert(plots, id)
	end
end
for id = 1, Region.totalPlots, 997 do
	pick(id)
end
for i = 1, #Region.Deposits do
	if i <= 20 or i % 5 == 0 then
		pick(Region.Deposits[i].plot)
	end
end
for i = 1, #Region.NpcFirms, 60 do
	pick(Region.NpcFirms[i].plot)
end
for _, id in plots do
	local yields, suitable = { n = 0 }, {}
	for _, pid in products do
		if Config.Products[pid].grow then
			yields.n += 1
			yields[yields.n] = Rules.cropYield(pid, id)
			table.insert(suitable, if Rules.cropSuitable(pid, id) then "1" else "0")
		end
	end
	local near = hasher()
	for r = 1, 3 do
		for _, q in Rules.neighbors(id, r) do
			near(q)
		end
	end
	local all = {}
	for _, d in Region.Deposits do
		all[d.id] = true
	end
	local poor = { buildings = {} }
	local rich = { buildings = { ["1"] = { type = "store", plot = 100, units = {} }, ["2"] = { type = "store", plot = 1995, units = {}, stored = true } }, stage = "ao", discovered = all }
	local function site(data)
		return list(buildingOrder, function(b)
			return code(Rules.canBuild(data, id, b))
		end)
	end
	local function only(u: string)
		return bits(products, function(pid)
			return Rules.productAllowed(u, pid, id, nil)
		end)
	end
	add("plots", {
		id = id, wood = table.find(Config.Woods, Rules.woodOf(id)), yields = yields, suitable = table.concat(suitable), near = near(),
		rent = list(KINDS, function(k)
			return Rules.marketRent(k, id)
		end),
		location = list(KINDS, function(k)
			return Rules.propertyLocation(k, id)
		end),
		apartment = Rules.apartmentPrice(id), quarry = list(Rules.quarryProducts(id)),
		poor = site(poor), rich = site(rich),
		mining = only("mining"), quarrying = only("quarrying"), crop = only("crop"),
		district = Region.districtName(id), urban = Region.isUrban(id),
	})
end

-- Компания для правил связей, материалов и автопарка. Та же собрана в rules.rs: company().
local function unit(t, product, sources, extra)
	local u = { type = t, product = product, level = 1, sources = sources or {}, stock = {} }
	for k, v in extra or {} do
		u[k] = v
	end
	return u
end
local data = { stage = "ip", discovered = {}, buildings = {
	["1"] = { type = "farm", plot = 11, units = { ["1"] = unit("crop", "wheat"), ["2"] = unit("sales", "wheat", { { b = "1", s = "1" } }) } },
	["2"] = { type = "factory", plot = 12, units = {
		["1"] = unit("purchase", "wheat", { { b = "1", s = "1" }, { port = true } }, { extra = { "coal" } }),
		["2"] = unit("manufacture", "flour", { { b = "2", s = "1" } }),
		["3"] = unit("sales", "brick", {}, { stock = { brick = { n = 5000.7, q = 50 }, glass = { n = 100, q = 50 } } }),
		["4"] = unit("purchase", nil),
		["5"] = unit("purchase", "iron", { { npc = "n_prom_base" }, { port = true }, { b = "1", s = "2" } }),
		["6"] = unit("advertise", "bread"),
		["7"] = unit("manufacture", "car", { { b = "2", s = "1" }, { b = "2", s = "2" }, { b = "2", s = "3" }, { b = "2", s = "5" } }),
	} },
	["3"] = { type = "store", plot = 13, units = { ["1"] = unit("purchase", "bread"), ["2"] = unit("retail", "bread", { { b = "3", s = "1" } }) } },
	["4"] = { type = "factory", plot = 2600, units = { ["1"] = unit("sales", "concrete", {}, { stock = { concrete = { n = 2000, q = 50 }, brick = { n = 300, q = 50 } } }) } },
	["5"] = { type = "logistics", plot = 14, units = { ["1"] = unit("fleet", "truck", {}, { qual = 40 }), ["2"] = unit("fleet", nil), ["3"] = unit("fleet", "van") } },
	["6"] = { type = "factory", plot = 15, stored = true, units = { ["1"] = unit("sales", "brick", {}, { stock = { brick = { n = 9999, q = 50 } } }), ["2"] = unit("fleet", "van") } },
	["7"] = { type = "factory", plot = 16, units = { ["1"] = unit("sales", "brick", {}, { stock = { brick = { n = 1500, q = 50 }, tiles = { n = 10, q = 50 } } }) } },
} }
local sources = { { port = true }, { npc = "n_cap_agro" }, { npc = "n_prom_base" }, { npc = "n_cap_style" }, { b = "9", s = "1" } }
for b = 1, 7 do
	for s = 1, 7 do
		if data.buildings[tostring(b)].units[tostring(s)] then
			table.insert(sources, { b = tostring(b), s = tostring(s) })
		end
	end
end
for b = 1, 8 do
	for s = 1, 7 do
		if b == 8 and s > 1 then
			break
		end
		add("sources", L(b, s, list(sources, function(src)
			return code(Rules.sourceAllowed(data, tostring(b), tostring(s), src))
		end)))
	end
end
for _, case in { { "retail", "bread", nil, "store" }, { "retail", "bread", { "milk" }, "store" }, { "purchase", "iron", { "coal" }, nil }, { "purchase", "fuel", nil, "gasstation" }, { "purchase", "fuel", nil, nil }, { "sales", "bread", nil, "factory" }, { "retail", nil, nil, "store" }, { "retail", "drugs", nil, "pharmacy" }, { "purchase", "tires", nil, "store" } } do
	local u = { type = case[1], product = case[2], extra = case[3] }
	add("extra", L(case[1], case[2], list(case[3]), case[4], list(products, function(id)
		return code(Rules.extraAllowed(u, id, nil, case[4]))
	end)))
end
for _, kind in KINDS do
	for city = 1, 3 do
		for _, floors in { 1, 2, 7 } do
			local plan, money = Rules.materialsPlan(data, kind, city, floors)
			local rows = { n = 0 }
			for _, id in products do
				if plan[id] then
					rows.n += 1
					rows[rows.n] = L(id, plan[id].need, plan[id].own, plan[id].buy, plan[id].cost)
				end
			end
			add("materials", L(kind, city, floors, money, Rules.materialsNote(plan, money), rows))
		end
	end
	for _, case in { { 1, 0, 0 }, { 1, 11.6, 950 }, { 3, 20, 1500 }, { 4, 3.2, 7000 } } do
		local b = { type = kind, plot = 1, floors = case[1], occupied = case[2], rent = case[3] }
		add("property", L(kind, case[1], case[2], case[3], Rules.propertySpace(b), Rules.propertyValue(b)))
	end
end
for _, ci in { 1, 2 } do
	local own = Rules.ownCarriers(data, ci)
	table.sort(own, function(a, b)
		return a.id < b.id
	end)
	add("own", list(own, function(k)
		return L(k.id, k.name, k.kind, k.speed, k.price)
	end))
end
local hired = { id = "hire:999:5:1", name = "ТК", kind = "truck", speed = 600, price = 0, rkm = 1.3, rkg = 0.013, owner = 999, city = 3, hire = true }
for _, case in { { 250, 3, 1 }, { 1, 7, 150 }, { 1999, 20, 33 } } do
	for _, id in { "wheat", "ring", "car" } do
		add("hire", L(id, case[1], case[2], case[3], Rules.tripCost(hired, id, case[1], case[2], case[3])))
	end
end
do
	local k = 0
	for a = 1, 200, 9 do
		for b = 1, 200, 13 do
			k += 1
			local cs = Rules.carriersOf(a)
			local n = (k - 1) % #cs + 1
			add("trips", L(a, b, n, Rules.km(a, b), Rules.travelDays(a, b, cs[n]), Rules.travelDays(a, b, cs[n], 1.3),
				Rules.transportCost("car", a, b), Rules.tripCost(cs[n], "steel", 250, a, b)))
		end
	end
end
for _, r in { 0, 75, 80, 100, 133, 175, 300 } do
	add("acceptance", L(r, Rules.rentAcceptance(r, 100)))
end
for _, r in reasons do
	add("reasons", r)
end

---------------------------------------------------------------------------
function _G.diReference(from: number): string
	local out, size = {}, 0
	for i = from, #lines do
		size += #lines[i] + 1
		if size > 95000 and #out > 0 then
			table.insert(out, "#next " .. i)
			return table.concat(out, "\n")
		end
		table.insert(out, lines[i])
	end
	table.insert(out, "#end " .. #lines)
	return table.concat(out, "\n")
end
return "строк: " .. #lines
