//! Создано `examples/bot_knowledge.rs`: прибыль шаблона за 180 дней и цена постройки,
//! тысячи $, в городах [`super::CITIES`]. `None` — шаблону в городе нет места.

/// Шаблон и по городам: (прибыль, цена постройки).
pub(super) type Row = (&'static str, [Option<(i32, i32)>; 4]);

pub(super) static KNOWLEDGE: &[Row] = &[
    (
        "farm_wheat",
        [
            Some((127, 85)),
            Some((23, 92)),
            Some((113, 81)),
            Some((22, 92)),
        ],
    ),
    (
        "farm_dairy",
        [
            Some((104, 93)),
            Some((-14, 90)),
            Some((63, 89)),
            Some((6, 101)),
        ],
    ),
    (
        "farm_cotton",
        [Some((51, 107)), None, Some((72, 81)), Some((67, 93))],
    ),
    (
        "forestry",
        [
            Some((125, 97)),
            Some((76, 94)),
            Some((101, 93)),
            Some((121, 96)),
        ],
    ),
    ("mine", [Some((152, 221)), None, None, None]),
    (
        "quarry",
        [Some((12, 73)), Some((7, 70)), Some((6, 69)), Some((10, 81))],
    ),
    (
        "bakery",
        [
            Some((113, 154)),
            Some((55, 151)),
            Some((38, 150)),
            Some((88, 162)),
        ],
    ),
    (
        "textile",
        [
            Some((542, 154)),
            Some((399, 151)),
            Some((401, 150)),
            Some((497, 162)),
        ],
    ),
    (
        "jewelry",
        [
            Some((4560, 144)),
            Some((3292, 141)),
            Some((2941, 140)),
            Some((4219, 152)),
        ],
    ),
    (
        "furniture",
        [
            Some((52, 154)),
            Some((-76, 151)),
            Some((30, 150)),
            Some((10, 162)),
        ],
    ),
    (
        "steelworks",
        [
            Some((589, 159)),
            Some((538, 156)),
            Some((302, 155)),
            Some((541, 167)),
        ],
    ),
    (
        "brickworks",
        [
            Some((-116, 158)),
            Some((-108, 155)),
            Some((-98, 154)),
            Some((-127, 166)),
        ],
    ),
    (
        "cement",
        [
            Some((-126, 164)),
            Some((-155, 161)),
            Some((-146, 160)),
            Some((-146, 172)),
        ],
    ),
    (
        "glassworks",
        [
            Some((-32, 144)),
            Some((-48, 141)),
            Some((-55, 140)),
            Some((-34, 152)),
        ],
    ),
    (
        "copperworks",
        [
            Some((-206, 149)),
            Some((-335, 146)),
            Some((-447, 145)),
            Some((-288, 157)),
        ],
    ),
    (
        "chips",
        [
            Some((641, 174)),
            Some((436, 171)),
            Some((400, 170)),
            Some((503, 182)),
        ],
    ),
    (
        "electronics",
        [
            Some((696, 149)),
            Some((-584, 146)),
            Some((-470, 145)),
            Some((-235, 157)),
        ],
    ),
    (
        "grocery",
        [
            Some((140, 80)),
            Some((-13, 77)),
            Some((157, 76)),
            Some((-73, 88)),
        ],
    ),
    (
        "clothes",
        [
            Some((-361, 69)),
            Some((88, 66)),
            Some((-63, 65)),
            Some((-81, 77)),
        ],
    ),
    (
        "jewelry_store",
        [
            Some((-1184, 69)),
            Some((-759, 66)),
            Some((-382, 65)),
            Some((-714, 77)),
        ],
    ),
    (
        "tech_store",
        [
            Some((-4637, 80)),
            Some((-3484, 77)),
            Some((-1343, 76)),
            Some((-4876, 88)),
        ],
    ),
    (
        "hardware",
        [
            Some((-1123, 77)),
            Some((-827, 74)),
            Some((-286, 73)),
            Some((-1455, 85)),
        ],
    ),
    (
        "farm_herbs",
        [
            Some((98, 85)),
            Some((14, 117)),
            Some((99, 81)),
            Some((158, 92)),
        ],
    ),
    (
        "chem_plant",
        [
            Some((21, 149)),
            Some((-15, 146)),
            Some((-34, 145)),
            Some((-9, 157)),
        ],
    ),
    (
        "pharma_plant",
        [
            Some((29, 149)),
            Some((-104, 146)),
            Some((-159, 145)),
            Some((-112, 157)),
        ],
    ),
    (
        "medequip_plant",
        [
            Some((2670, 154)),
            Some((922, 151)),
            Some((564, 150)),
            Some((1180, 162)),
        ],
    ),
    (
        "pharmacy",
        [
            Some((-1, 79)),
            Some((99, 76)),
            Some((-33, 75)),
            Some((-204, 87)),
        ],
    ),
    (
        "farm_sugar",
        [
            Some((72, 85)),
            Some((-1, 92)),
            Some((39, 81)),
            Some((1, 92)),
        ],
    ),
    (
        "farm_sunflower",
        [Some((20, 86)), None, Some((16, 82)), Some((66, 93))],
    ),
    (
        "farm_potato",
        [
            Some((89, 86)),
            Some((-12, 86)),
            Some((71, 81)),
            Some((22, 93)),
        ],
    ),
    (
        "orchard",
        [Some((47, 86)), None, Some((44, 81)), Some((105, 92))],
    ),
    (
        "coffee_farm",
        [None, None, Some((303, 81)), Some((165, 93))],
    ),
    (
        "ranch",
        [
            Some((336, 93)),
            Some((34, 90)),
            Some((204, 89)),
            Some((107, 101)),
        ],
    ),
    (
        "poultry",
        [
            Some((67, 93)),
            Some((-45, 90)),
            Some((30, 89)),
            Some((-4, 101)),
        ],
    ),
    (
        "sugar_mill",
        [
            Some((-162, 154)),
            Some((-174, 151)),
            Some((-96, 150)),
            Some((-187, 162)),
        ],
    ),
    (
        "oil_mill",
        [
            Some((-125, 154)),
            Some((-175, 151)),
            Some((-201, 150)),
            Some((-150, 162)),
        ],
    ),
    (
        "pasta_plant",
        [
            Some((-74, 154)),
            Some((-252, 151)),
            Some((-276, 150)),
            Some((-208, 162)),
        ],
    ),
    (
        "crisps_plant",
        [
            Some((-60, 154)),
            Some((-89, 151)),
            Some((-16, 150)),
            Some((-94, 162)),
        ],
    ),
    (
        "coffee_roaster",
        [
            Some((-159, 154)),
            Some((-237, 151)),
            Some((-292, 150)),
            Some((-165, 162)),
        ],
    ),
    (
        "dairy_plant",
        [
            Some((-231, 153)),
            Some((-345, 150)),
            Some((-317, 149)),
            Some((-338, 161)),
        ],
    ),
    (
        "meat_plant",
        [
            Some((-55, 178)),
            Some((-113, 175)),
            Some((-240, 174)),
            Some((-127, 186)),
        ],
    ),
    (
        "tannery",
        [
            Some((-99, 164)),
            Some((-149, 161)),
            Some((-275, 160)),
            Some((-167, 172)),
        ],
    ),
    (
        "candy_plant",
        [
            Some((128, 149)),
            Some((-110, 146)),
            Some((16, 145)),
            Some((-112, 157)),
        ],
    ),
    (
        "juice_plant",
        [
            Some((-97, 144)),
            Some((-160, 141)),
            Some((-225, 140)),
            Some((-118, 152)),
        ],
    ),
    (
        "soda_plant",
        [
            Some((-56, 144)),
            Some((-130, 141)),
            Some((-120, 140)),
            Some((-133, 152)),
        ],
    ),
    (
        "jeans_plant",
        [
            Some((214, 154)),
            Some((132, 151)),
            Some((144, 150)),
            Some((200, 162)),
        ],
    ),
    (
        "shoe_plant",
        [
            Some((226, 144)),
            Some((-69, 141)),
            Some((-25, 140)),
            Some((387, 152)),
        ],
    ),
    ("oil_well", [None, None, None, None]),
    (
        "plastic_plant",
        [
            Some((-50, 224)),
            Some((-239, 221)),
            Some((-413, 220)),
            Some((-145, 232)),
        ],
    ),
    (
        "toy_plant",
        [
            Some((250, 234)),
            Some((5, 231)),
            Some((-180, 230)),
            Some((126, 242)),
        ],
    ),
    (
        "battery_plant",
        [
            Some((6, 249)),
            Some((-313, 246)),
            Some((-296, 245)),
            Some((-296, 257)),
        ],
    ),
    (
        "tv_plant",
        [
            Some((-46, 254)),
            Some((-1645, 251)),
            Some((-1575, 250)),
            Some((-1129, 262)),
        ],
    ),
    (
        "laptop_plant",
        [
            Some((2934, 254)),
            Some((82, 251)),
            Some((-86, 250)),
            Some((1407, 262)),
        ],
    ),
    (
        "console_plant",
        [
            Some((-586, 249)),
            Some((-2550, 246)),
            Some((-2748, 245)),
            Some((-1620, 257)),
        ],
    ),
    (
        "appliance_plant",
        [
            Some((3146, 254)),
            Some((1467, 251)),
            Some((1031, 250)),
            Some((1783, 262)),
        ],
    ),
    (
        "deli",
        [
            Some((-642, 91)),
            Some((110, 88)),
            Some((-17, 87)),
            Some((400, 99)),
        ],
    ),
    (
        "market",
        [
            Some((-185, 91)),
            Some((-157, 88)),
            Some((-15, 87)),
            Some((-318, 99)),
        ],
    ),
    (
        "snacks",
        [
            Some((-176, 91)),
            Some((19, 88)),
            Some((-31, 87)),
            Some((-319, 99)),
        ],
    ),
    (
        "fashion",
        [
            Some((-1218, 80)),
            Some((-397, 77)),
            Some((-168, 76)),
            Some((-1514, 88)),
        ],
    ),
    (
        "toy_store",
        [
            Some((-1948, 80)),
            Some((-450, 77)),
            Some((-589, 76)),
            Some((-2287, 88)),
        ],
    ),
    (
        "home_tech",
        [
            Some((-4387, 91)),
            Some((-2501, 88)),
            Some((-2044, 87)),
            Some((-3983, 99)),
        ],
    ),
    (
        "coffee_shop",
        [
            Some((-214, 80)),
            Some((-185, 77)),
            Some((-70, 76)),
            Some((106, 88)),
        ],
    ),
    (
        "academy_life",
        [
            Some((-211, 315)),
            Some((-185, 312)),
            Some((-179, 311)),
            Some((-198, 323)),
        ],
    ),
    (
        "academy_tech",
        [
            Some((-211, 315)),
            Some((-185, 312)),
            Some((-179, 311)),
            Some((-198, 323)),
        ],
    ),
    (
        "refinery",
        [
            Some((-160, 224)),
            Some((-328, 221)),
            Some((-498, 220)),
            Some((-244, 232)),
        ],
    ),
    (
        "gas_station",
        [
            Some((48, 64)),
            Some((38, 61)),
            Some((3, 60)),
            Some((103, 72)),
        ],
    ),
    (
        "car_dealer",
        [
            Some((-3968, 109)),
            Some((-2539, 106)),
            Some((-2135, 105)),
            Some((-3548, 117)),
        ],
    ),
    (
        "car_plant",
        [
            Some((6166, 364)),
            Some((4044, 361)),
            Some((3210, 360)),
            Some((4598, 372)),
        ],
    ),
    (
        "logistics_co",
        [
            Some((-4973, 83)),
            Some((-4972, 80)),
            Some((-4972, 79)),
            Some((-4962, 91)),
        ],
    ),
];
