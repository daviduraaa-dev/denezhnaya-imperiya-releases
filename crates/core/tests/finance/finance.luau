-- Три компании и 90 вечеров. Между действиями сразу разбираем ящики, как в одном мире Rust.
local Exchange, Market = require("Exchange"), require("Market")
local Bank, PrivateBank, Freight = require("Bank"), require("PrivateBank"), require("Freight")
local Region, Rules, Config = require("Region"), require("Rules"), require("Config")
local Sim, Npc, Cities = require("Sim"), require("Npc"), require("Cities")
local function company(cash, stage)
	return { cash = cash, day = 0, stage = stage, buildings = {}, months = {}, cur = { rev = 0, cost = 0 },
		brand = {}, stats = { int = 1, cha = 1, str = 1, dex = 1, lead = 1, trade = 1 },
		res = {}, resPts = {}, shipments = {}, energy = 100, xp = {} }
end
local owner = { UserId = 1, DisplayName = "Эмитент" }
local investor = { UserId = 2, DisplayName = "Инвестор" }
local banker = { UserId = 3, DisplayName = "Банкир" }
local a, b, c = company(2e7, "ao"), company(1e6, "ip"), company(2e6, "ooo")
local companies = { a, b, c }
local cid = Exchange.cidOf(1)
local function collect()
	Exchange.flush()
	Exchange.collect(owner, a)
	Exchange.collect(investor, b)
end

local ctx = { cities = Cities.new(nil, Random.new(1990)), npc = Npc.new(1990) }
PrivateBank.firmsIn = function(ci) return #ctx.npc:firmsIn(ci) end
Region.ensureCity(1)
local plot
for id, p in Region.Plots do
	if p.city == 1 and not p.npc and not p.water and not p.deposit then
		plot = id
		break
	end
end
local function desk(kind, rate)
	local u = { type = kind, rate = rate, level = 1, stock = {}, sources = {} }
	u.staff = Config.unitWorkers(u)
	return u
end
local bank = { type = "bank", plot = plot, units = { ["1"] = desk("bankdep", 0.06), ["2"] = desk("banklend", 0.15) }, vault = 2e6, share = 0.5 }
c.buildings["1"] = bank
local entry = { k = PrivateBank.keyOf(3, "1"), o = 3, nm = "Банк", dep = 0.06, lend = 0.15 }

local hired = { id = "hire:999:5:1", kind = "truck", rkm = 1, rkg = 0.012, cap = 100000 }
local freight = {}
for _, n in { 1, 199, 200, 201, 1000 } do
	local cost = Rules.hireCost(hired, "steel", n, 3, 1)
	assert(Freight.reserve(hired, n))
	Freight.pay(hired, cost, "steel", n, 3, 1)
	Freight.flush()
	local inc = Freight.pending(999)
	table.insert(freight, { n, cost, inc.cash, inc.kg, inc.trips, inc.fuel["5:1"] })
end

local h = { 10, 11, 9.8, 10.2, 10.4 }
local sig = Market.vol(h)
local formulas = { sig, Market.premium("call", 12, 11, 0.25, sig), Market.premium("put", 12, 13, 0.25, sig) }
local initial = {}
for _, npc in Market.NPC do
	table.insert(initial, Market.npcValue(npc, 0))
end
Exchange.publish(owner, a)
assert(Exchange.offer(investor, b, cid, 100000, 0.05))
collect()
Exchange.joined[owner] = -6
assert(Exchange.respond(owner, a, next(a.ex.inbox), true))
collect()
assert(Exchange.ipo(owner, a, 440000, 12))
os.now = 3
assert(Exchange.order(investor, b, cid, "b", 1000, 13))
collect()
assert(Exchange.issueBond(owner, a, 1000000, 0.12, 12))
assert(Exchange.buyBond(investor, b, cid, 200000))
collect()
assert(Exchange.buyOfz(investor, b, 100000, 12))
assert(Exchange.buyOption(investor, b, cid, "call", 1, 30, 100))
assert(Exchange.order(investor, b, "n1", "b", 500, 60))
assert(Exchange.order(investor, b, "n1", "b", 100, 60, { lev = true }))
assert(Bank.deposit(b, 20000, 3))
local daily = {}
for day = 1, 90 do
	os.now = day * 3
	if day == 2 then
		assert(PrivateBank.playerBorrow(b, 2, entry, 100000, 12, Sim.netWorth(b)))
		-- В общем мире выданные деньги сразу уходят из доступной ликвидности.
		local _, ledger = PrivateBank._get(entry.k)
		bank.liq = ledger.liq
	end
	ctx.cities:beginDay(companies)
	for _, d in companies do
		Sim.produceDay(d, ctx)
	end
	ctx.cities.rng = Random.part(1990, 2, ctx.cities.day, 0)
	ctx.cities:endDay()
	for _, d in companies do
		Sim.endDay(d, ctx)
	end
	PrivateBank.flushPayments(b)
	PrivateBank.collect(banker, c)
	Exchange.endDay(owner, a)
	collect()
	Exchange.endDay(investor, b)
	Exchange.publish(owner, a)
	local r, npc = Exchange.list[cid], Exchange.list.n1
	npc.v = Market.npcValue(Market.NPC[1], day / 30)
	-- После сделок первого дня сдвига нет. Затем шаг три секунды.
	if day == 1 then r.dt, npc.dt = os.now, os.now end
	Exchange._mergeList(Exchange.list, {}, os.now)
	table.insert(daily, { a.cash, b.cash, c.cash, bank.vault, bank.liq, bank.dep, bank.lend,
		b.ex.loan, b.bank.loans[1] and b.bank.loans[1].balance or 0, r.p, npc.p, npc.v, Sim.netWorth(b) })
end
return { initial = initial, formulas = formulas, daily = daily, freight = freight }
