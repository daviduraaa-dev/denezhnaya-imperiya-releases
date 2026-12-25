-- Все игровые данные как есть. Функции и обратные таблицы (linesOf, byProduct…) пропускаются.
local Config, Research = require("Config"), require("Research")
local Cosmetics, Templates = require("Cosmetics"), require("Templates")

local function plain(v)
	if v == math.huge then
		return "inf"
	end
	if type(v) ~= "table" then
		return v
	end
	local out = {}
	for k, x in v do
		if type(x) ~= "function" then
			out[k] = plain(x)
		end
	end
	return out
end

local scalars = {}
for k, v in Config do
	if type(v) == "number" then
		scalars[k] = v
	end
end
local lines = {}
for _, id in Research.LineOrder do
	table.insert(lines, plain(Research.Lines[id]))
end
local items = {}
for _, id in Cosmetics.order do
	table.insert(items, plain(Cosmetics.items[id]))
end
local kg = {}
for id in Config.Products do
	kg[id] = Config.productKg(id)
end

return {
	scalars = scalars,
	freightKm = Config.FREIGHT_KM,
	freightKg = Config.FREIGHT_KG,
	woods = plain(Config.Woods),
	products = plain(Config.Products),
	productOrder = Config.ProductOrder,
	productKg = kg,
	units = plain(Config.Units),
	producing = Config.PRODUCING,
	industries = plain(Config.Industries),
	industryOrder = Config.IndustryOrder,
	industryOf = Config.industryOf,
	carriers = plain(Config.Carriers),
	carrierOrder = Config.CARRIER_ORDER,
	buildings = plain(Config.Buildings),
	buildingOrder = Config.BuildingOrder,
	stages = plain(Config.STAGES),
	stageRank = Config.STAGE_RANK,
	property = plain(Config.Property),
	settings = plain(Config.Settings),
	stats = plain(Config.Stats),
	statOrder = Config.StatOrder,
	lines = lines,
	hard = Research.HARD,
	breakthrough = Research.BREAKTHROUGH,
	baseCost = Research.BASE_COST,
	maxQ = Research.MAX_Q,
	npcGenDays = Research.NPC_GEN_DAYS,
	templates = plain(Templates),
	cosmetics = {
		series = Cosmetics.Series,
		typePrice = Cosmetics.TypePrice,
		skinTypes = Cosmetics.SkinTypes,
		premium = Cosmetics.Premium,
		premiumBank = Cosmetics.PremiumBank,
		decor = Cosmetics.Decor,
		setShare = Cosmetics.SET_SHARE,
		items = items,
	},
}
