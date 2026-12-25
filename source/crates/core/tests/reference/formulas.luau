-- Значения общих формул на сетке аргументов. Строка — { аргументы…, результаты… }.
-- res — сколько этапов изучено в КАЖДОЙ линии исследований (лишнее обрезают сами формулы).
local Config, Research = require("Config"), require("Research")
local Cosmetics = require("Cosmetics")

local out = {}
local function rows(name)
	local t = {}
	out[name] = t
	return function(...)
		table.insert(t, { ... })
	end
end
local function sorted(t)
	local keys = {}
	for k in t do
		table.insert(keys, k)
	end
	table.sort(keys)
	return keys
end
local function studied(n)
	local res = {}
	for _, id in Research.LineOrder do
		res[id] = n
	end
	return res
end
local LEVELS = { 1, 2, 3, 5, 9 }
local RES = { 0, 1, 3, 6, 20 }

-- персонаж
local add = rows("character")
for level = 1, Config.MAX_STAT do
	local data = { stats = { str = level, lead = level } }
	add(level, Config.statBonus(data, "lead", 0.01), Config.xpNeed(level), Config.maxEnergy(data), Config.trainCost(level),
		Config.workCooldown(level), Config.prospectRadius(level), Config.prospectChance(level))
end

-- отделы
add = rows("capacity")
local units = sorted(Config.Units)
for _, id in units do
	local u = Config.Units[id]
	for _, level in LEVELS do
		for _, product in u.products or { "flour", "chip", "car" } do
			add(id, level, product, Config.unitCapacity(id, level, product), Config.upgradeCost(id, level),
				Config.unitWorkers({ type = id, level = level }), Config.needsSources(id))
		end
	end
end
add = rows("effective")
for _, id in units do
	for _, product in Config.Units[id].products or { "flour", "phone", "car" } do
		for _, n in RES do
			for _, staff in { 0, 3, 11, 1000 } do
				local u = { type = id, level = 4, product = product, staff = staff, qual = 10 * n }
				local lead = math.min(7 * n + 1, Config.MAX_STAT)
				local data = { res = studied(n), stats = { lead = lead } }
				add(id, product, n, lead, staff, Config.staffing(u), Config.workQuality(data, u), Config.effectiveCapacity(data, u))
			end
		end
	end
end
add = rows("qualTarget")
for _, salary in { 0, 300, 899.5, 900, 1234, 5000 } do
	for _, avg in { 450, 900, 1777 } do
		add(salary, avg, Config.qualTarget(salary, avg))
	end
end

-- недвижимость
add = rows("building")
for _, id in Config.BuildingOrder do
	for _, floors in { 1, 2, 7, 15 } do
		local b = { type = id, floors = floors }
		add(id, floors, Config.buildingHeight(b), Config.buildingInvested(b))
	end
end
add = rows("floorMaterials")
for _, id in sorted(Config.Property) do
	add(id, Config.floorMaterialsValue(id))
end
add = rows("category")
for _, id in Config.ProductOrder do
	add(id, Config.categoryOf(id))
end

-- запись денег и дат
add = rows("money")
for _, n in { 0, 1, 9.5, 12, 999, 999.5, 1000, 12345, 123456, 1234567, 500000.49, 98765432101, 1e15, -1, -0.4, -999.5, -1234567.8 } do
	add(n, Config.money(n))
end
add = rows("date")
for _, day in { 0, 1, 29, 30, 359, 360, 361, 719, 12345, 99999 } do
	add(day, Config.dateString(day))
end

-- исследования
add = rows("stages")
for _, id in Research.LineOrder do
	local line = Research.Lines[id]
	for i = 0, #line.stages + 1 do
		local e = Research.effects(line, i)
		local s = line.stages[i]
		add(id, i, Research.stageCost(line, i), Research.stageName(line, i), if s then Research.describe(s) else "",
			e.q, e.out, e.cost, e.price, e.clients, e.risk)
	end
end
add = rows("production")
for _, product in Config.ProductOrder do
	for _, n in RES do
		local q, o, c = Research.production({ res = studied(n) }, product)
		add(product, n, q, o, c, Research.maxGen({ res = studied(n) }, product))
	end
end
add = rows("generation")
for _, product in Config.ProductOrder do
	for _, g in { 0, 0.4, 1.5, 4, 8.7, 30 } do
		local e = Research.genEffects(product, g)
		add(product, g, e.q, e.price, e.cost, Research.fairPrice(product, 100, g, 20), Research.fairPrice(product, 260, g, 47.3))
	end
end
add = rows("npcGen")
for _, id in Config.ProductOrder do
	for _, day in { 0, 5999, 6000, 33000, 250000, 9999999 } do
		for salt = 0, 5 do
			add(id, day, salt, Research.npcGen(id, day, salt))
		end
	end
end
add = rows("novelty")
for _, age in { 18, 30, 37.5, 40, 51, 70 } do
	for _, g in { 0, 2, 5, 5.5 } do
		add(g, 5, age, Research.noveltyK(age), Research.noveltyMul(g, 5, age))
	end
end
add = rows("industry")
for _, id in Config.IndustryOrder do
	add(id, Research.firstLine(id), Research.industryName(id, Config))
end
add("bank", Research.firstLine("bank"), Research.industryName("bank", Config))

-- косметика: куплены один скин серии, премиум-офис, премиум-банк и набор украшений
add = rows("cosmetics")
local cos = {}
for _, id in { "pink.farm", "poop", "vaultbank", "set.decor" } do
	Cosmetics.grant(cos, id)
end
for _, id in Cosmetics.order do
	local item = Cosmetics.items[id]
	add(id, Cosmetics.owns(cos, id), if item.contents then Cosmetics.missingPrice(cos, id) else -1)
end
add = rows("wear")
local skins = { "pink", "chocolate", "silver", "gold", "poop", "twist", "vaultbank", "piggybank" }
for _, bType in Config.BuildingOrder do
	for _, skin in skins do
		add(bType, skin, Cosmetics.canWear(cos, bType, skin))
	end
end

return out
