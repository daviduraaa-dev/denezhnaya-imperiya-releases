//! Косметика: серии скинов по видам зданий, премиум-здания, украшения и наборы.
//!
//! Здесь только состав, цены и правила; внешний вид — забота графики. Цены — исходные, в Robux:
//! чем их заменить, решает пользователь (задача 14). Номера товаров разработчика Roblox не переносятся.

use di_lang::{Key, Phrase, phrase};
use std::sync::LazyLock;

use crate::buildings::Building::{self, *};

#[derive(Debug)]
pub struct SeriesDef {
    pub name: Key,
    pub desc: Key,
}

keyed_table! {
    /// Серия скинов: покупается по видам зданий.
    pub enum Series: SeriesDef {
        Pink = "pink" => SeriesDef { name: Key("Розовая серия"), desc: Key("Пастельно-розовые стены, белая отделка, бантик на крыше, фонари и стела с сердечком") },
        Chocolate = "chocolate" => SeriesDef { name: Key("Шоколадная серия"), desc: Key("Шоколадные стены с кремовой отделкой, завитушка с глазками, фонари и стела с завитком") },
        Silver = "silver" => SeriesDef { name: Key("Серебряная серия"), desc: Key("Полированный металл с блеском, светящийся шар, фонари и стела со звездой") },
        Gold = "gold" => SeriesDef { name: Key("Золотая серия"), desc: Key("Золото и блеск, сияющий шар на крыше, фонари и стела с короной") },
    }
}

#[derive(Debug)]
pub struct PremiumDef {
    pub name: Key,
    pub building: Building,
    pub price: u32,
    /// Премиум-офис, к которому банк сделан в пару.
    pub pair: Option<Premium>,
    pub desc: Key,
}

keyed_table! {
    /// Премиум-здание: только на свой вид (бизнес-центр или банк).
    pub enum Premium: PremiumDef {
        Poop = "poop" => PremiumDef { name: Key("Весёлая какашка"), building: Building::Office, price: 199, pair: None, desc: Key("Живое мультяшное здание: моргает, следит за вами глазками, подпрыгивает с сердечками и брызгает шоколадом") },
        Twist = "twist" => PremiumDef { name: Key("Твист-башня"), building: Building::Office, price: 249, pair: None, desc: Key("Стеклянная башня, каждый этаж повёрнут; растёт с этажами") },
        GoldSky = "goldsky" => PremiumDef { name: Key("Золотой небоскрёб"), building: Building::Office, price: 299, pair: None, desc: Key("Золотые уступы с тёмной полосой и сияющим шпилем") },
        PinkOffice = "pinkoffice" => PremiumDef { name: Key("Розовый офис"), building: Building::Office, price: 249, pair: None, desc: Key("Розовый каркас со стеклянными стенами, сад на крыше и сердце") },
        VaultBank = "vaultbank" => PremiumDef { name: Key("Золотое хранилище"), building: Building::Bank, price: 249, pair: Some(Premium::GoldSky), desc: Key("Банк-храм с золотыми колоннами и куполом: штурвал крутится, дверь-сейф приоткрывается, из жёлобов сыплются монеты") },
        CrystalBank = "crystalbank" => PremiumDef { name: Key("Хрустальный банк"), building: Building::Bank, price: 249, pair: Some(Premium::Twist), desc: Key("Закрученная хрустальная башня: над крышей вращается кольцо с долларами, по поясу бегут котировки биржи") },
        PiggyBank = "piggybank" => PremiumDef { name: Key("Розовая копилка"), building: Building::Bank, price: 199, pair: Some(Premium::PinkOffice), desc: Key("Живая свинка-копилка: моргает, шевелит ушами, крутит хвостиком, ловит монеты в прорезь и подпрыгивает с сердечками") },
        MoneyBag = "moneybag" => PremiumDef { name: Key("Мешок с деньгами"), building: Building::Bank, price: 199, pair: Some(Premium::Poop), desc: Key("Мультяшный мешок с глазками: следит за вами, подмигивает, подпрыгивает, из завязки вылетают купюры") },
    }
}

#[derive(Debug)]
pub struct DecorDef {
    pub name: Key,
    pub price: u32,
    pub desc: Key,
}

keyed_table! {
    /// Украшение: надевается на любой вид здания.
    pub enum Decor: DecorDef {
        DollarGold = "dollargold" => DecorDef { name: Key("Золотой доллар"), price: 99, desc: Key("Крутящаяся золотая монета со знаком доллара на крыше") },
        DollarSilver = "dollarsilver" => DecorDef { name: Key("Серебряный доллар"), price: 69, desc: Key("Крутящаяся серебряная монета на крыше") },
        DollarPink = "dollarpink" => DecorDef { name: Key("Розовый доллар"), price: 69, desc: Key("Крутящаяся розовая монета на крыше") },
        Cats = "cats" => DecorDef { name: Key("Розовые котики"), price: 99, desc: Key("Три котика перед входом, один машет лапкой") },
        Fountain = "fountain" => DecorDef { name: Key("Фонтан"), price: 49, desc: Key("Мраморный фонтан с двумя чашами перед входом") },
        Flags = "flags" => DecorDef { name: Key("Флаги"), price: 39, desc: Key("Три флага на флагштоках перед входом") },
        Neon = "neon" => DecorDef { name: Key("Неоновая вывеска"), price: 79, desc: Key("Светящаяся вывеска с вашим именем перед входом") },
    }
}

/// Цена скина серии: простые здания дешевле, крупные производства дороже.
/// `None` — у здания нет скинов серий.
pub const fn skin_price(building: Building) -> Option<u32> {
    match building {
        Farm | Forestry | Quarry | Store | Pharmacy | Housing => Some(49),
        Mine | Factory | FoodPlant | Dairy | MeatPlant | Confectionery | Drinks | Office
        | Clinic => Some(99),
        OilWell | Petrochem | TechPlant | Academy | Mall => Some(149),
        Bank | CarPlant | GasStation | CarShop | Logistics => None,
    }
}

/// Набор стоит 60% от покупки по отдельности.
pub const SET_SHARE: f64 = 0.6;

/// Номер товара в [`catalog`].
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(try_from = "u8")]
pub struct CosmeticId(u8);

/// Номер из сетевой команды: неизвестный товар не читается.
impl TryFrom<u8> for CosmeticId {
    type Error = &'static str;
    fn try_from(n: u8) -> Result<Self, Self::Error> {
        // без перевода: команда с испорченным номером
        Self::from_index(usize::from(n)).ok_or("Нет такого товара")
    }
}

impl CosmeticId {
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    pub fn from_index(index: usize) -> Option<Self> {
        (index < catalog().len()).then_some(Self(index as u8))
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::from_index(catalog().iter().position(|item| item.key == key)?)
    }

    pub fn item(self) -> &'static CosmeticItem {
        &catalog()[self.index()]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CosmeticKind {
    /// Скин серии для одного вида зданий.
    Series(Series, Building),
    Premium(Premium),
    Decor(Decor),
    /// Набор: товары, которые он выдаёт.
    Set(Vec<CosmeticId>),
}

#[derive(Debug)]
pub struct CosmeticItem {
    pub key: String,
    pub name: Phrase,
    pub price: u32,
    pub kind: CosmeticKind,
}

/// Все товары. Порядок постоянный: каждый набор идёт сразу за своим содержимым.
pub fn catalog() -> &'static [CosmeticItem] {
    static CATALOG: LazyLock<Vec<CosmeticItem>> = LazyLock::new(build_catalog);
    &CATALOG
}

fn build_catalog() -> Vec<CosmeticItem> {
    let mut items = Vec::new();
    for &series in Series::ALL {
        let (key, name) = (series.key(), series.def().name);
        let skins = Building::ALL.iter().filter_map(|&building| {
            Some(CosmeticItem {
                key: format!("{key}.{}", building.key()),
                name: phrase!(
                    "{series}: {building}##скин",
                    series = name,
                    building = building.def().name
                ),
                price: skin_price(building)?,
                kind: CosmeticKind::Series(series, building),
            })
        });
        add_with_set(&mut items, skins, key, phrase!("{name} целиком", name));
    }
    for (building, key, name) in [
        (Office, "premium", Key("Все премиум-здания")),
        (Bank, "premiumbank", Key("Все премиум-банки")),
    ] {
        let own = Premium::ALL.iter().filter(|p| p.def().building == building);
        let premium = own.map(|&p| CosmeticItem {
            key: p.key().into(),
            name: p.def().name.into(),
            price: p.def().price,
            kind: CosmeticKind::Premium(p),
        });
        add_with_set(&mut items, premium, key, name.into());
    }
    let decor = Decor::ALL.iter().map(|&d| CosmeticItem {
        key: d.key().into(),
        name: d.def().name.into(),
        price: d.def().price,
        kind: CosmeticKind::Decor(d),
    });
    add_with_set(&mut items, decor, "decor", phrase!("Все украшения"));
    items
}

fn add_with_set(
    items: &mut Vec<CosmeticItem>,
    contents: impl Iterator<Item = CosmeticItem>,
    key: &str,
    name: Phrase,
) {
    let first = items.len();
    items.extend(contents);
    let sum: u32 = items[first..].iter().map(|item| item.price).sum();
    let ids = (first..items.len()).map(|i| CosmeticId(i as u8)).collect();
    items.push(CosmeticItem {
        key: format!("set.{key}"),
        name,
        price: (f64::from(sum) * SET_SHARE / 10.0).floor() as u32 * 10 - 1,
        kind: CosmeticKind::Set(ids),
    });
}

/// Что надето вместо обычного вида здания.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Skin {
    Series(Series),
    Premium(Premium),
}

impl Skin {
    pub fn fits(self, building: Building) -> bool {
        match self {
            Self::Series(_) => skin_price(building).is_some(),
            Self::Premium(premium) => premium.def().building == building,
        }
    }

    /// Все облики здания: сначала серии, затем премиум.
    pub fn all_for(building: Building) -> impl Iterator<Item = Self> {
        let series = Series::ALL.iter().map(|&s| Self::Series(s));
        let premium = Premium::ALL.iter().map(|&p| Self::Premium(p));
        series.chain(premium).filter(move |s| s.fits(building))
    }

    pub fn name(self) -> Key {
        match self {
            Self::Series(series) => series.def().name,
            Self::Premium(premium) => premium.def().name,
        }
    }

    pub fn desc(self) -> Key {
        match self {
            Self::Series(series) => series.def().desc,
            Self::Premium(premium) => premium.def().desc,
        }
    }
}

/// Купленное. Набор отдельно не хранится: он куплен, когда куплено всё его содержимое.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wardrobe {
    skins: [[bool; Building::COUNT]; Series::COUNT],
    premium: [bool; Premium::COUNT],
    decor: [bool; Decor::COUNT],
}

impl Wardrobe {
    pub fn owns(&self, id: CosmeticId) -> bool {
        match &id.item().kind {
            CosmeticKind::Series(series, building) => self.skins[series.index()][building.index()],
            CosmeticKind::Premium(premium) => self.premium[premium.index()],
            CosmeticKind::Decor(decor) => self.decor[decor.index()],
            CosmeticKind::Set(contents) => contents.iter().all(|&c| self.owns(c)),
        }
    }

    /// Выдать товар; набор — всё содержимое.
    pub fn grant(&mut self, id: CosmeticId) {
        match &id.item().kind {
            CosmeticKind::Series(series, building) => {
                self.skins[series.index()][building.index()] = true;
            }
            CosmeticKind::Premium(premium) => self.premium[premium.index()] = true,
            CosmeticKind::Decor(decor) => self.decor[decor.index()] = true,
            CosmeticKind::Set(contents) => contents.iter().for_each(|&c| self.grant(c)),
        }
    }

    /// Сколько стоило бы докупить недостающее из набора по отдельности; не набор — 0.
    pub fn missing_price(&self, id: CosmeticId) -> u32 {
        let CosmeticKind::Set(contents) = &id.item().kind else {
            return 0;
        };
        let missing = contents.iter().filter(|&&c| !self.owns(c));
        missing.map(|c| c.item().price).sum()
    }

    /// Премиум — только на свой вид зданий, серия — на те, для которых куплена.
    pub fn can_wear(&self, building: Building, skin: Skin) -> bool {
        match skin {
            Skin::Series(series) => self.skins[series.index()][building.index()],
            Skin::Premium(premium) => {
                self.premium[premium.index()] && premium.def().building == building
            }
        }
    }

    pub fn can_decorate(&self, decor: Decor) -> bool {
        self.decor[decor.index()]
    }
}

/// Вид одного рода зданий игрока.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub skin: Option<Skin>,
    pub decor: Option<Decor>,
}

/// Что надето на каждый вид зданий.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Looks(pub [Look; Building::COUNT]);

impl Looks {
    /// Снять то, чем игрок не владеет.
    pub fn sanitize(&mut self, wardrobe: &Wardrobe) {
        for (&building, look) in Building::ALL.iter().zip(&mut self.0) {
            look.skin = look.skin.filter(|&s| wardrobe.can_wear(building, s));
            look.decor = look.decor.filter(|&d| wardrobe.can_decorate(d));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_building_lists_only_what_fits() {
        let count = |b| Skin::all_for(b).count();
        assert_eq!((count(Farm), count(Office), count(Bank)), (4, 8, 4));
        assert_eq!((count(CarShop), count(GasStation)), (0, 0));
        let mut seen: Vec<_> = Building::ALL
            .iter()
            .flat_map(|&b| Skin::all_for(b))
            .collect();
        seen.sort_by_key(|s| s.name());
        seen.dedup();
        assert_eq!(seen.len(), Series::COUNT + Premium::COUNT);
    }

    #[test]
    fn sanitize_removes_only_what_is_not_owned() {
        let mut wardrobe = Wardrobe::default();
        for key in ["pink.farm", "poop", "cats"] {
            wardrobe.grant(CosmeticId::from_key(key).unwrap());
        }
        let pink = Some(Skin::Series(Series::Pink));
        let poop = Some(Skin::Premium(Premium::Poop));
        let mut looks = Looks::default();
        let mut wear = |building: Building, skin, decor| {
            looks.0[building.index()] = Look { skin, decor };
        };
        wear(Farm, pink, Some(Decor::Cats));
        wear(Mine, pink, Some(Decor::Neon));
        wear(Office, poop, None);
        wear(Bank, poop, Some(Decor::Cats));
        looks.sanitize(&wardrobe);
        let look = |building: Building| looks.0[building.index()];
        let worn = |skin, decor| Look { skin, decor };
        assert_eq!(look(Farm), worn(pink, Some(Decor::Cats)));
        assert_eq!(look(Mine), worn(None, None));
        assert_eq!(look(Office), worn(poop, None));
        assert_eq!(look(Bank), worn(None, Some(Decor::Cats)));
    }
}
