-- Эталон экономики: 360 дней сервера с исходными Sim, Npc, Cities, News и семью разными компаниями.
-- Порядок дня — как в цикле server/init.server.lua. Госбанк считает проценты и овердрафт; банки, биржу и наём перевозчиков проверяет tests/finance.
-- Случайные числа: вместо одного общего генератора — по одному на часть дня, как в di_core::economy.
local Config, Region, Rules = require("Config"), require("Region"), require("Rules")
local Npc, Cities, Sim, News = require("Npc"), require("Cities"), require("Sim"), require("News")

local SEED, DAYS = 1990, 360
local PRICES, EVENTS = 1, 2 -- назначения генераторов, см. crates/core/src/economy/mod.rs

local taken = {}
local function free(p, zone)
	return (zone == nil or p.zone == zone) and not p.water and not p.decor and not p.npc and not p.deposit and not taken[p.id]
end
-- первый свободный участок района; в лесу и холмах застройка не мешает
local function plotOf(city, zone)
	Region.ensureCity(city)
	local c = Region.Cities[city]
	for id = c.firstId, c.lastId do
		local p = Region.Plots[id]
		if free(p, zone) or (zone == "forest" and p.zone == zone and not p.water and not p.npc and not p.deposit and not taken[id]) then
			taken[id] = true
			return id
		end
	end
	error("нет участка " .. zone .. " в городе " .. city)
end
local function plotNear(plot)
	for _, id in Rules.neighbors(plot, 1) do
		if not Region.Plots[id].water and not Region.Plots[id].npc and not taken[id] then
			taken[id] = true
			return id
		end
	end
	error("нет соседнего участка")
end

local function wage(city)
	return Rules.baseWage(Region.Cities[city])
end
local function at(b, s)
	return { b = tostring(b), s = tostring(s) }
end
local function npc(id)
	return { npc = id }
end
local PORT = { port = true }
local function unit(kind, product, sources, extra)
	local u = { type = kind, product = product, level = 1, sources = sources or {}, stock = {}, staff = 0 }
	for k, v in extra or {} do
		u[k] = v
	end
	return u
end
local function building(kind, plot, units, extra)
	local b = { type = kind, plot = plot, units = {} }
	for i, u in units or {} do
		b.units[tostring(i)] = u
	end
	for k, v in extra or {} do
		b[k] = v
	end
	return b
end
local function estate(kind, plot, floors, rent, extra)
	local b = building(kind, plot, {}, { floors = floors, occupied = 0, soldUnits = 0 })
	b.rent = math.floor(Rules.marketRent(Config.Buildings[kind].property, plot) * rent)
	for k, v in extra or {} do
		b[k] = v
	end
	return b
end
local function company(name, cash, list, extra)
	local buildings = {}
	for i, b in list do
		buildings[tostring(i)] = b
	end
	local data = {
		name = name, cash = cash, day = 0, brand = {}, months = {}, cur = { rev = 0, cost = 0 }, energy = 100,
		stats = { int = 1, cha = 1, str = 1, dex = 1, lead = 1, trade = 1 }, xp = {}, res = {}, resPts = {},
		discovered = {}, reserves = {}, shipments = {}, buildings = buildings,
	}
	for k, v in extra or {} do
		data[k] = v
	end
	return data
end

-- город с наименьшим населением: свободных работников в нём не хватит на всех
local small = 1
for ci, c in Region.Cities do
	if c.population < Region.Cities[small].population then
		small = ci
	end
end
local shop = plotOf(1, "center")
local mall = plotNear(shop)
local function deposit(id)
	local d = Region.depositById[id]
	return d.plot
end

local companies = {
	-- полная цепочка: поле → мука → хлеб → магазин и опт, реклама, исследования
	company("Колос", 1e6, {
		building("farm", plotOf(1, "farmland"), {
			unit("crop", "wheat", nil, { level = 3, salary = wage(1) * 1.3 }),
			unit("livestock", "milk", nil, { level = 2 }),
			unit("sales", "milk", { at(1, 2) }),
			unit("research", nil, nil, { line = "farming", level = 3 }),
		}),
		building("factory", plotOf(1, "industrial"), {
			unit("purchase", "wheat", { at(1, 1), npc("n_cap_agro"), npc("n_port_agro") }, { level = 3 }),
			unit("manufacture", "flour", { at(2, 1) }, { level = 3 }),
			unit("manufacture", "bread", { at(2, 2) }, { level = 2 }),
			unit("sales", "bread", { at(2, 3) }),
			unit("research", nil, nil, { line = "milling", level = 2 }),
		}),
		building("store", shop, {
			unit("purchase", "bread", { at(2, 3), npc("n_cap_agro"), PORT }, { level = 2, extra = { "milk" } }),
			unit("retail", "bread", { at(3, 1) }, { level = 3, price = 17, extra = { "milk" }, prices = { milk = 5.5 }, salary = wage(1) * 1.2 }),
			unit("advertise", "bread", nil, { budget = 900 }),
			unit("advertise", "milk", nil, { budget = 150 }),
		}),
	}),
	-- поколения: телефоны своей сборки, академия, перевозка самолётом, компоненты из других городов
	company("Квант", 2e7, {
		building("factory", plotOf(2, "industrial"), {
			unit("purchase", "chip", { npc("n_cap_chip"), PORT }, { level = 1, carrier = "c2_5" }),
			unit("purchase", "glass", { npc("n_prom_build"), PORT }, { level = 1 }),
			unit("manufacture", "phone", { at(1, 1), at(1, 2) }, { level = 1, salary = wage(2) * 1.4 }),
			unit("sales", "phone", { at(1, 3) }, { export = false, carrier = "c2_5" }),
		}),
		building("store", plotOf(1, "center"), {
			unit("purchase", "phone", { at(1, 4), PORT }, { extra = { "computer" } }),
			unit("retail", "phone", { at(2, 1) }, { level = 2, price = 310, extra = { "computer" }, prices = { computer = 690 } }),
			unit("advertise", "phone", nil, { budget = 2000 }),
		}),
		building("academy", plotOf(1, "residential"), {
			unit("research", nil, nil, { line = "phones", level = 6 }),
			unit("research", nil, nil, { line = "chips", level = 4 }),
		}),
		building("store", plotOf(3, "center"), {
			unit("purchase", "phone", { at(1, 4) }, { carrier = "c3_1" }),
			unit("retail", "phone", { at(4, 1) }, { price = 280 }),
		}),
	}, { res = { phones = 3, computers = 1 }, resPts = { phones = 12000 }, stats = { int = 3, cha = 12, str = 2, dex = 1, lead = 9, trade = 6 } }),
	-- недра, лес, сталь и мебель, свой автопарк, заправка и автосалон
	company("Руда", 1.5e7, {
		building("mine", deposit("d3"), {
			unit("mining", "iron", nil, { level = 2 }),
			unit("sales", "iron", { at(1, 1) }, { level = 1 }),
		}, { reserve = 40000 }),
		building("mine", deposit("d4"), { unit("mining", "coal", nil, { level = 1 }) }, { reserve = 180000 }),
		building("factory", plotOf(2, "industrial"), {
			unit("purchase", "iron", { at(1, 1), npc("n_prom_base") }, { level = 2 }),
			unit("purchase", "coal", { at(2, 1), npc("n_prom_base") }),
			unit("manufacture", "steel", { at(3, 1), at(3, 2) }, { level = 2 }),
			unit("sales", "steel", { at(3, 3) }, { export = false, carrier = "c2_4" }),
			unit("research", nil, nil, { line = "steel", level = 2 }),
		}),
		building("forestry", plotOf(3, "forest"), {
			unit("logging", "timber", nil, { level = 4 }),
			unit("sales", "timber", { at(4, 1) }, { level = 3, export = false, carrier = "own:5:1" }),
		}, { reserve = 60000, reserveMax = 60000 }),
		building("logistics", plotOf(3, "industrial"), {
			unit("fleet", "truck", { at(5, 2), at(5, 3) }, { level = 2 }),
			unit("purchase", "truck", { PORT }),
			unit("purchase", "fuel", { PORT }),
		}),
		building("factory", plotOf(1, "industrial"), {
			unit("purchase", "timber", { at(4, 2) }, { level = 2 }),
			unit("purchase", "steel", { at(3, 4) }),
			unit("manufacture", "planks", { at(6, 1) }, { level = 3 }),
			unit("manufacture", "furniture", { at(6, 3) }),
			unit("manufacture", "tools", { at(6, 2) }),
			unit("sales", "furniture", { at(6, 4) }),
			unit("sales", "tools", { at(6, 5) }),
		}),
		building("carshop", plotOf(1, "residential"), {
			unit("purchase", "car", { PORT }, { extra = { "van", "truck" } }),
			unit("retail", "car", { at(7, 1) }, { price = 2300, extra = { "van", "truck" }, prices = { van = 3300, truck = 5000 } }),
		}),
		building("gasstation", plotOf(4, "residential"), {
			unit("purchase", "fuel", { PORT }, { level = 2 }),
			unit("retail", "fuel", { at(8, 1) }, { level = 2, price = 19.5 }),
		}),
		building("quarry", plotOf(2, "hills"), { unit("quarrying", "limestone"), unit("sales", "limestone", { at(9, 1) }) }),
		building("mine", deposit("h3"), { unit("mining", "iron") }, { reserve = 220000, stored = true }),
	}, { stats = { int = 1, cha = 4, str = 8, dex = 1, lead = 1, trade = 11 } }),
	-- недвижимость: дома делят спрос, ТЦ рядом с чужим магазином, клиника и аптека в Речном
	company("Дом", 1e6, {
		estate("housing", plotOf(1, "residential"), 12, 0.8),
		estate("housing", plotOf(1, "residential"), 9, 1, { soldUnits = 20 }),
		estate("housing", plotOf(3, "residential"), 12, 0.7),
		estate("office", plotOf(1, "center"), 6, 1.1),
		estate("mall", mall, 2, 0.9),
		estate("clinic", plotOf(3, "center"), 6, 0.9),
		building("pharmacy", plotOf(3, "center"), {
			unit("purchase", "drugs", { PORT }, { level = 3 }),
			unit("retail", "drugs", { at(7, 1) }, { level = 4, price = 33 }),
			unit("advertise", "drugs", nil, { budget = 400 }),
		}),
		estate("housing", plotOf(2, "residential"), 3, 1, { stored = true }),
		-- товара больше, чем покупателей: видно, сколько их приводит ТЦ по соседству
		building("store", plotNear(mall), {
			unit("purchase", "tshirt", { PORT }, { level = 6 }),
			unit("retail", "tshirt", { at(9, 1) }, { level = 6, price = 70 }),
		}),
	}),
	-- почти без денег: товар и реклама урезаны кассой, из-за низкой зарплаты люди уходят
	company("Бедняк", 2500, {
		building("factory", plotOf(4, "industrial"), {
			unit("purchase", "wheat", { npc("n_port_agro"), PORT }, { salary = wage(4) * 0.5, staff = 2, qual = 40 }),
			unit("sales", "wheat", { at(1, 1) }, { salary = wage(4) * 0.8 }),
		}),
		building("store", plotOf(4, "center"), {
			unit("purchase", "tshirt", { PORT }),
			unit("retail", "tshirt", { at(2, 1) }, { price = 60 }),
			unit("advertise", "tshirt", nil, { budget = 300 }),
		}),
	}),
	-- перекупает всю пшеницу страны раньше других и забирает всех свободных людей маленького города
	company("Скупщик", 2e7, {
		building("factory", plotOf(small, "center"), {
			unit("purchase", "wheat", { npc("n_cap_agro"), npc("n_port_agro") }, { level = 9 }),
			unit("purchase", "wheat", { npc("n_port_agro"), npc("n_cap_agro"), PORT }, { level = 9 }),
			unit("sales", "wheat", { at(1, 1), at(1, 2) }, { level = 9 }),
			unit("research", nil, nil, { line = "mining", level = 9, salary = wage(small) * 2 }),
			unit("research", nil, nil, { line = "foodproc", level = 9 }),
			unit("research", nil, nil, { line = "textile", level = 9 }),
		}),
		building("academy", plotOf(small, "center"), {
			unit("research", nil, nil, { line = "cars", level = 9 }),
			unit("research", nil, nil, { line = "tvs", level = 9 }),
			unit("research", nil, nil, { line = "drugs", level = 9 }),
			unit("research", nil, nil, { line = "materials", level = 9 }),
			unit("research", nil, nil, { line = "logging", level = 9 }),
			unit("research", nil, nil, { line = "livestock", level = 9 }),
			unit("research", nil, nil, { line = "refining", level = 9 }),
		}),
	}),
	-- тот же город и та же пшеница, но в очереди последний
	company("Опоздавший", 3e6, {
		building("factory", plotOf(small, "center"), {
			unit("purchase", "wheat", { npc("n_cap_agro"), npc("n_port_agro"), PORT }, { level = 4 }),
			unit("manufacture", "flour", { at(1, 1) }, { level = 4 }),
			unit("sales", "flour", { at(1, 2) }, { level = 3 }),
		}),
		building("store", plotOf(small, "center"), {
			unit("purchase", "bread", { PORT }),
			unit("retail", "bread", { at(2, 1) }, { price = 16 }),
		}),
	}),
}

-- события: действия игрока и мира перед утром этого дня
local function act(day, kind, c, b, s, value)
	return { day = day, kind = kind, c = c, b = b and tostring(b), s = s and tostring(s), value = value }
end
local events = {
	act(1, "work", 1, 1, 1, 0.9), act(4, "unlink", 3, 5, 2), act(3, "work", 1, 2, 3, 1), act(4, "work", 1, 3, 2, 0.75), act(5, "work", 1, 3, 3, 0.5),
	act(6, "work", 1, 2, 4, 0.2), act(7, "work", 1, 2, 1, 0.6), act(20, "work", 3, 1, 1, 1), act(21, "work", 3, 4, 1, 0.4),
	act(40, "work", 3, 5, 1, 0.8), act(41, "work", 3, 9, 1, 0.3),
	act(30, "price", 1, 3, 2, 21), act(45, "salary", 1, 2, 2, wage(1) * 0.55), act(90, "salary", 1, 2, 2, wage(1) * 1.5),
	act(60, "gen", 2, 1, 3, 2), act(150, "gen", 2, 1, 3, 9), act(70, "rent", 4, 1, nil, 3000), act(200, "rent", 4, 4, nil, 2000),
	act(80, "store", 3, 10, nil, 0), act(130, "store", 3, 3, nil, 1), act(160, "store", 3, 3, nil, 0),
	act(120, "collapse", 1, nil, nil, 1), act(140, "collapse", 1, nil, nil, 57), act(210, "level", 1, 3, 2, 6),
	act(220, "budget", 2, 2, 3, 0), act(240, "xp", 1, nil, nil, 900), act(250, "cash", 5, nil, nil, 50000),
}

local cities = Cities.new(nil, Random.new(SEED))
local ctx = { npc = Npc.new(SEED), cities = cities }
cities.onNews = News.add
News.init(nil, function()
	return cities.day
end)
News.MAX = { world = 100000, region = 100000 }

local function run(e)
	local data = companies[e.c]
	local b = e.b and data.buildings[e.b]
	local u = b and e.s and b.units[e.s]
	if e.kind == "work" then
		local stat = Config.Units[u.type].stat
		local n, text = Sim.work(data, b, u, e.value, ctx)
		Sim.addXp(data, stat, Config.WORK_XP * (0.5 + 0.5 * e.value))
		e.made, e.text = n, text
	elseif e.kind == "price" or e.kind == "salary" or e.kind == "gen" or e.kind == "level" or e.kind == "budget" then
		u[e.kind] = e.value
	elseif e.kind == "unlink" then
		u.sources = {}
	elseif e.kind == "rent" then
		b.rent = e.value
	elseif e.kind == "store" then
		b.stored = e.value == 1
	elseif e.kind == "collapse" then
		cities.rng = Random.part(SEED, EVENTS, 100000 + e.day, 0)
		cities:collapse(e.value)
	elseif e.kind == "xp" then
		Sim.addXp(data, "lead", e.value)
	elseif e.kind == "cash" then
		data.cash += e.value
	end
end

-- ровный снимок: одинаковый порядок зданий и отделов, без служебных полей
local function copy(v)
	if type(v) ~= "table" then
		return v
	end
	local out = {}
	for k, x in v do
		out[k] = copy(x)
	end
	return out
end
local function snapshot(data)
	local out = copy(data)
	out.newsFlags, out._notices = nil, nil
	out.worth = Sim.netWorth(data)
	return out
end
local function cityRow(st)
	return { st.pop, st.age, st.wage, st.unemp, st.avgQual, st.med, st.birth, st.econ, st.mig, st.free }
end
local function market(npcs)
	local out = {}
	for _, f in Region.NpcFirms do
		local st, row = npcs.firms[f.id], {}
		for _, o in f.offers or {} do
			table.insert(row, st.offers[o.product].price)
			table.insert(row, st.offers[o.product].stock)
		end
		for _, r in f.retail or {} do
			table.insert(row, st.retail[r.product].price)
		end
		table.insert(out, row)
	end
	return out
end

local start = {}
for _, data in companies do
	table.insert(start, snapshot(data))
end
local daily, monthly, towns, prices = {}, {}, {}, {}
local firstTown = {}
for _, st in cities.st do
	table.insert(firstTown, { st.pop, st.age, st.wage, st.unemp, st.avgQual, st.med })
end

for day = 1, DAYS do
	for _, e in events do
		if e.day == day then
			run(e)
		end
	end
	ctx.npc:dayStart(cities.day)
	cities:beginDay(companies)
	local entries, property = {}, {}
	for _, data in companies do
		local shops, estates = Sim.produceDay(data, ctx)
		table.move(shops, 1, #shops, #entries + 1, entries)
		table.move(estates, 1, #estates, #property + 1, property)
	end
	Sim.propertyMarket(property, companies, ctx)
	Sim.retailMarket(entries, ctx)

	-- генератор цен — свой у каждой фирмы
	local firm, left, rng = 0, 0, nil
	local counts = {}
	for _, f in Region.NpcFirms do
		table.insert(counts, if f.retail then #f.retail else 0)
	end
	ctx.npc.rng = { NextNumber = function()
		while left == 0 do
			firm += 1
			left = counts[firm]
			if left > 0 then
				rng = Random.part(SEED, PRICES, cities.day, firm - 1)
			end
		end
		left -= 1
		return rng:NextNumber()
	end }
	ctx.npc:afterMarket()
	cities.rng = Random.part(SEED, EVENTS, cities.day, 0)
	cities:endDay()
	local row = {}
	for _, data in companies do
		Sim.endDay(data, ctx)
		for _, n in data._notices or {} do
			local before = #News.lists.world + #News.lists.region
			News.tech(data.name, n.line, n.stage)
			assert(#News.lists.world + #News.lists.region == before + 1, "новость об этапе")
		end
		data._notices = nil
		News.checkPlayer(data.name, data)
		table.insert(row, data.cash)
	end
	table.insert(daily, row)
	if day % 30 == 0 then
		local list = {}
		for _, data in companies do
			table.insert(list, snapshot(data))
		end
		table.insert(monthly, list)
	end
	if day % 90 == 0 then
		local list = {}
		for _, st in cities.st do
			table.insert(list, cityRow(st))
		end
		table.insert(towns, list)
		table.insert(prices, market(ctx.npc))
	end
end

local function titles(list)
	local out = {}
	for _, item in list do
		table.insert(out, { item.day, item.city or 0, item.text })
	end
	return out
end

return {
	small = small, start = start, events = events, firstTown = firstTown, daily = daily, monthly = monthly, towns = towns, prices = prices,
	world = titles(News.lists.world), region = titles(News.lists.region),
}
